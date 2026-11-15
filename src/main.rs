//! TimerVisual — três timers (1, 5 e 15 minutos) com sons e sincronização NTP.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod barra;
mod ntp;
mod sons;

use std::sync::{Arc, mpsc};
use std::time::Duration;

use eframe::egui::{
    self, Align, Button, Color32, Context, DragValue, FontData, FontDefinitions, FontFamily,
    FontId, IconData, Key, Label, Layout, Margin, Pos2, RichText, Sense, Stroke, TextEdit,
    TextStyle, Theme, Ui, Vec2, ViewportBuilder, ViewportCommand, ViewportId, WindowLevel,
};

// ---- Cores do tema ----
const FUNDO: Color32 = Color32::from_rgb(28, 28, 34);
const TEXTO: Color32 = Color32::from_rgb(235, 235, 240);
const TEXTO_SUAVE: Color32 = Color32::from_rgb(150, 150, 165);
const COR1: Color32 = Color32::from_rgb(66, 165, 245);
const COR5: Color32 = Color32::from_rgb(102, 187, 106);
const COR15: Color32 = Color32::from_rgb(255, 167, 38);
const COR_MUDO: Color32 = Color32::from_rgb(183, 28, 28);
const COR_FIXO: Color32 = Color32::from_rgb(21, 101, 192);

const DICA_OPCOES: &str = "Opções: NTP, offset, reiniciar (ou clique direito na janela)";
const TIMEOUT_NTP: Duration = Duration::from_millis(3000);

type ResultadoNtp = (String, std::io::Result<f64>);

struct TimerApp {
    // ---- Estado dos timers ----
    diferenca_ntp: f64, // NTP - relógio local (segundos)
    modo_agora: bool,   // referência = instante atual (como --agora)
    referencia: f64,    // segundos Unix
    ultimo_minuto: i64,
    offset: i32,

    // ---- Interface ----
    silenciar: bool,
    sempre_visivel: bool,
    ultimo_toque: String,
    status: String,
    dica_opcoes: String,
    servidor: String,
    titulo: String,
    sincronizacao: Option<mpsc::Receiver<ResultadoNtp>>,

    // ---- Menu de opções (janela própria, como o ContextMenuStrip original) ----
    menu: Option<EstadoMenu>,
    tamanho_menu: Vec2,
}

struct EstadoMenu {
    posicao: Pos2, // coordenadas de tela
    focado: bool,
}

impl TimerApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configurar_estilo(&cc.egui_ctx);
        let mut app = Self {
            diferenca_ntp: 0.0,
            modo_agora: false,
            referencia: 0.0,
            ultimo_minuto: 0,
            offset: 0,
            silenciar: false,
            sempre_visivel: false,
            ultimo_toque: String::new(),
            status: String::new(),
            dica_opcoes: DICA_OPCOES.to_owned(),
            servidor: "time.windows.com".to_owned(),
            titulo: String::new(),
            sincronizacao: None,
            menu: None,
            tamanho_menu: Vec2::new(220.0, 280.0),
        };
        app.definir_referencia();
        app.sincronizar(&cc.egui_ctx);
        app
    }

    // =====================================================================
    // Lógica dos timers (mesma regra da versão original)
    // =====================================================================
    fn agora(&self) -> f64 {
        ntp::agora_local() + self.diferenca_ntp
    }

    fn definir_referencia(&mut self) {
        let agora = self.agora();
        let base = if self.modo_agora {
            agora
        } else {
            // Arredonda para o último quarto de hora (:00, :15, :30, :45)
            let seg = agora.floor() as i64;
            (seg - seg.rem_euclid(60 * 15)) as f64
        };
        self.referencia = base + f64::from(self.offset);
        self.ultimo_minuto = self.minuto_atual(agora);
    }

    fn minuto_atual(&self, agora: f64) -> i64 {
        ((agora - self.referencia) / 60.0).floor() as i64
    }

    /// Verifica a virada de minuto (toca o som) e atualiza o título da janela.
    fn tick(&mut self, ctx: &Context) {
        let agora = self.agora();
        let minuto = self.minuto_atual(agora);
        if minuto > self.ultimo_minuto {
            self.tocar(minuto, agora);
        }
        self.ultimo_minuto = minuto;

        let decorrido = agora - self.referencia;
        let faltando = (60.0 - decorrido.rem_euclid(60.0)).ceil() as i64;
        let mudo = if self.silenciar { "🔇 " } else { "" };
        let titulo = format!("{mudo}Faltando: {faltando}s");
        if titulo != self.titulo {
            ctx.send_viewport_cmd(ViewportCommand::Title(titulo.clone()));
            self.titulo = titulo;
        }
    }

    fn tocar(&mut self, minuto: i64, agora: f64) {
        let (som, desc) = if minuto.rem_euclid(15) == 0 {
            ("Vela15".to_owned(), "Vela 15".to_owned())
        } else if minuto.rem_euclid(5) == 0 {
            ("Vela5".to_owned(), "Vela 5".to_owned())
        } else {
            let m = minuto.rem_euclid(5);
            (format!("Minuto{m}"), format!("Minuto {m}"))
        };

        let hora = chrono::DateTime::from_timestamp(agora.floor() as i64, 0)
            .map(|d| d.with_timezone(&chrono::Local).format("%H:%M").to_string())
            .unwrap_or_default();
        let mudo = if self.silenciar { " (mudo)" } else { "" };
        self.ultimo_toque = format!("{hora} · {desc}{mudo}");

        if !self.silenciar {
            let _ = sons::tocar(&som);
        }
    }

    fn alternar_silenciar(&mut self, ctx: &Context) {
        self.silenciar = !self.silenciar;
        if self.silenciar {
            sons::parar();
        }
        self.tick(ctx);
    }

    fn alternar_sempre_visivel(&mut self, ctx: &Context) {
        self.sempre_visivel = !self.sempre_visivel;
        let nivel = if self.sempre_visivel { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal };
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(nivel));
    }

    // =====================================================================
    // NTP (em thread separada para não travar a interface)
    // =====================================================================
    fn sincronizar(&mut self, ctx: &Context) {
        let servidor = self.servidor.trim().to_owned();
        if servidor.is_empty() || self.sincronizacao.is_some() {
            return;
        }
        self.status = format!("Sincronizando com {servidor}…");
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let resultado = ntp::obter_diferenca(&servidor, TIMEOUT_NTP);
            let _ = tx.send((servidor, resultado));
            ctx.request_repaint();
        });
        self.sincronizacao = Some(rx);
    }

    fn verificar_sincronizacao(&mut self) {
        let Some(rx) = &self.sincronizacao else { return };
        let (servidor, resultado) = match rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                (self.servidor.clone(), Err(std::io::Error::other("thread encerrada")))
            }
        };
        self.sincronizacao = None;

        match resultado {
            Ok(dif) => {
                self.diferenca_ntp = dif;
                self.status = format!("NTP {servidor}: {dif:+.3}s");
            }
            Err(e) => {
                self.diferenca_ntp = 0.0;
                self.status = format!("Falha no NTP ({:?}) — relógio local", e.kind());
            }
        }
        self.dica_opcoes = self.status.clone();
        if self.modo_agora {
            self.ultimo_minuto = self.minuto_atual(self.agora());
        } else {
            self.definir_referencia();
        }
    }

    // =====================================================================
    // Interface
    // =====================================================================
    fn linha(&self, ui: &mut Ui, titulo: &str, cor: Color32, periodo: f64, largura_rotulo: f32) {
        let decorrido = self.agora() - self.referencia;
        let pos = decorrido.rem_euclid(periodo);
        let resta = (periodo - pos).ceil() as i64;
        let texto = format!("{:02}:{:02}", (resta / 60) % 60, resta % 60);

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.allocate_ui_with_layout(
                Vec2::new(largura_rotulo, 26.0),
                Layout::left_to_right(Align::Center),
                |ui| ui.label(RichText::new(titulo).color(cor).font(fonte_negrito(12.0))),
            );
            ui.vertical(|ui| {
                ui.add_space(2.0);
                barra::barra(ui, pos / periodo, cor, &texto, 22.0);
                ui.add_space(2.0);
            });
        });
    }

    fn alternador(ui: &mut Ui, icone: &str, ligado: bool, cor_ligado: Color32, dica: &str) -> bool {
        let botao = Button::new(RichText::new(icone).font(fonte_icone(13.0)))
            .min_size(Vec2::new(30.0, 24.0))
            .fill(if ligado { cor_ligado } else { FUNDO })
            .stroke(Stroke::new(1.0, TEXTO_SUAVE));
        ui.add(botao).on_hover_text(dica).clicked()
    }

    /// Conteúdo do menu de opções. Retorna `true` quando o menu deve fechar.
    fn menu(&mut self, ui: &mut Ui) -> bool {
        let ctx = ui.ctx().clone();
        let mut fechar = false;
        ui.spacing_mut().item_spacing.y = 4.0;

        let status = if self.status.is_empty() { "—" } else { self.status.as_str() };
        ui.add_enabled(false, Label::new(status));
        ui.separator();

        ui.label(RichText::new("Servidor NTP:").color(TEXTO_SUAVE));
        ui.add(TextEdit::singleline(&mut self.servidor).desired_width(f32::INFINITY));
        egui::CollapsingHeader::new("Servidores conhecidos").show(ui, |ui| {
            for s in ntp::SERVIDORES {
                if ui.selectable_label(self.servidor == *s, *s).clicked() {
                    self.servidor = (*s).to_owned();
                }
            }
        });
        let livre = self.sincronizacao.is_none();
        if ui.add_enabled(livre, Button::new("Sincronizar NTP")).clicked() {
            self.sincronizar(&ctx);
            fechar = true;
        }
        ui.separator();

        ui.label(RichText::new("Offset (segundos):").color(TEXTO_SUAVE));
        let offset = ui.add(DragValue::new(&mut self.offset).range(-3600..=3600).speed(1.0));
        if offset.changed() {
            self.definir_referencia();
        }
        ui.separator();

        if ui
            .button("Começar agora")
            .on_hover_text("Reinicia os 3 timers a partir deste instante")
            .clicked()
        {
            self.modo_agora = true;
            self.definir_referencia();
            fechar = true;
        }
        if ui
            .button("Alinhar ao relógio")
            .on_hover_text("Alinha os timers aos quartos de hora (:00, :15, :30, :45)")
            .clicked()
        {
            self.modo_agora = false;
            self.definir_referencia();
            fechar = true;
        }
        fechar
    }

    fn abrir_menu(&mut self, ctx: &Context, posicao_local: Pos2) {
        let origem = ctx.input(|i| i.viewport().inner_rect).map_or(Pos2::ZERO, |r| r.min);
        self.menu = Some(EstadoMenu { posicao: origem + posicao_local.to_vec2(), focado: false });
    }

    /// Mostra o menu numa janela nativa sem borda (pode ultrapassar os limites da janela principal).
    fn mostrar_menu(&mut self, ctx: &Context) {
        let Some(estado) = &self.menu else { return };
        let construtor = ViewportBuilder::default()
            .with_title("Opções")
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_always_on_top()
            .with_position(estado.posicao)
            .with_inner_size(self.tamanho_menu);

        let fechar = ctx.show_viewport_immediate(ViewportId::from_hash_of("opcoes"), construtor, |ui, _| {
            let ctx = ui.ctx().clone();
            let quadro = egui::Frame::popup(ui.style()).corner_radius(0.0).shadow(egui::Shadow::NONE);
            let r = quadro.show(ui, |ui| {
                ui.set_width(200.0);
                self.menu(ui)
            });

            // Ajusta o tamanho da janela ao conteúdo
            let tamanho = r.response.rect.size();
            if (tamanho - self.tamanho_menu).length() > 0.5 {
                self.tamanho_menu = tamanho;
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(tamanho));
            }

            // Fecha ao perder o foco (clique fora), com Esc ou ao pedir para fechar
            let (focado, esc, pedido) = ctx.input(|i| {
                (i.viewport().focused, i.key_pressed(Key::Escape), i.viewport().close_requested())
            });
            let mut fechar = r.inner || esc || pedido;
            if let Some(estado) = &mut self.menu {
                match focado {
                    Some(true) => estado.focado = true,
                    Some(false) if estado.focado => fechar = true,
                    _ => {}
                }
            }
            fechar
        });
        if fechar {
            self.menu = None;
        }
    }
}

impl eframe::App for TimerApp {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.verificar_sincronizacao();
        self.tick(ctx);
        ctx.request_repaint_after(Duration::from_millis(100));
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        // Atalhos: M = silenciar, T = sempre visível (fora de campos de texto)
        if !ctx.egui_wants_keyboard_input() && self.menu.is_none() {
            if ctx.input(|i| i.key_pressed(Key::M)) {
                self.alternar_silenciar(&ctx);
            }
            if ctx.input(|i| i.key_pressed(Key::T)) {
                self.alternar_sempre_visivel(&ctx);
            }
        }

        let quadro = egui::Frame::NONE
            .fill(FUNDO)
            .inner_margin(Margin { left: 8, right: 8, top: 8, bottom: 4 });
        egui::CentralPanel::default().frame(quadro).show(ui, |ui| {
            // Fundo clicável (clique direito abre o menu de opções)
            let fundo = ui.interact(ui.max_rect(), ui.scope_id().with("fundo"), Sense::click());
            ui.spacing_mut().item_spacing.y = 0.0;

            let largura_rotulo = ["1 min", "5 min", "15 min"]
                .iter()
                .map(|t| {
                    ui.fonts_mut(|f| {
                        f.layout_no_wrap((*t).to_owned(), fonte_negrito(12.0), TEXTO).size().x
                    })
                })
                .fold(0.0, f32::max);

            self.linha(ui, "1 min", COR1, 60.0, largura_rotulo);
            self.linha(ui, "5 min", COR5, 5.0 * 60.0, largura_rotulo);
            self.linha(ui, "15 min", COR15, 15.0 * 60.0, largura_rotulo);

            // Rodapé: botões compactos + último toque
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let icone = if self.silenciar { "🔇" } else { "🔊" };
                let dica = "Silenciar / reativar (tecla M)";
                if Self::alternador(ui, icone, self.silenciar, COR_MUDO, dica) {
                    self.alternar_silenciar(&ctx);
                }
                let dica = "Sempre visível, por cima das outras janelas (tecla T)";
                if Self::alternador(ui, "📌", self.sempre_visivel, COR_FIXO, dica) {
                    self.alternar_sempre_visivel(&ctx);
                }

                let engrenagem = Button::new(RichText::new("⚙").font(fonte_icone(13.0)))
                    .min_size(Vec2::new(30.0, 24.0))
                    .fill(FUNDO)
                    .stroke(Stroke::new(1.0, TEXTO_SUAVE));
                let resposta = ui.add(engrenagem).on_hover_text(&self.dica_opcoes);
                if resposta.clicked() {
                    self.abrir_menu(&ctx, resposta.rect.left_bottom());
                }

                ui.add_space(2.0);
                ui.label(RichText::new(&self.ultimo_toque).size(11.0).color(TEXTO_SUAVE));
            });

            if fundo.secondary_clicked()
                && let Some(pos) = fundo.interact_pointer_pos()
            {
                self.abrir_menu(&ctx, pos);
            }
        });

        self.mostrar_menu(&ctx);
    }
}

fn fonte_icone(tamanho: f32) -> FontId {
    FontId::new(tamanho, FontFamily::Name("icones".into()))
}

fn fonte_negrito(tamanho: f32) -> FontId {
    FontId::new(tamanho, FontFamily::Name("bold".into()))
}

/// Usa a Segoe UI do Windows (se existir) e o tema escuro da versão original.
fn configurar_estilo(ctx: &Context) {
    let mut fontes = FontDefinitions::default();
    let padrao = fontes.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut negrito = padrao;

    let pasta = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let carregar = |arquivo: &str| std::fs::read(format!(r"{pasta}\Fonts\{arquivo}")).ok();
    if let Some(dados) = carregar("segoeui.ttf") {
        fontes.font_data.insert("segoe".into(), Arc::new(FontData::from_owned(dados)));
        fontes.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    if let Some(dados) = carregar("segoeuib.ttf") {
        fontes.font_data.insert("segoe_b".into(), Arc::new(FontData::from_owned(dados)));
        negrito.insert(0, "segoe_b".into());
    }
    fontes.families.insert(FontFamily::Name("bold".into()), negrito);

    // Ícones do rodapé (🔊 🔇 📌 ⚙): Segoe UI Symbol, com os emojis do egui como reserva.
    let mut icones: Vec<String> = fontes
        .families
        .get(&FontFamily::Proportional)
        .map(|f| f.iter().filter(|n| !n.starts_with("segoe")).cloned().collect())
        .unwrap_or_default();
    if let Some(dados) = carregar("seguisym.ttf") {
        fontes.font_data.insert("segoe_sym".into(), Arc::new(FontData::from_owned(dados)));
        icones.insert(0, "segoe_sym".into());
    }
    fontes.families.insert(FontFamily::Name("icones".into()), icones);
    ctx.set_fonts(fontes);

    ctx.set_theme(Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.interaction.selectable_labels = false;
        s.text_styles.insert(TextStyle::Body, FontId::proportional(12.0));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(12.0));
        s.visuals.panel_fill = FUNDO;
        s.visuals.widgets.noninteractive.fg_stroke.color = TEXTO;
        s.visuals.widgets.inactive.fg_stroke.color = TEXTO;
    });
}

fn icone_janela() -> Option<IconData> {
    let bytes = include_bytes!("../Timer.ico");
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Ico).ok()?;
    let rgba = img.to_rgba8();
    Some(IconData { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() })
}

fn main() -> eframe::Result {
    let mut viewport = ViewportBuilder::default()
        .with_title("Timer")
        .with_inner_size([300.0, 120.0])
        .with_resizable(false)
        .with_maximize_button(false);
    if let Some(icone) = icone_janela() {
        viewport = viewport.with_icon(icone);
    }
    let opcoes = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    eframe::run_native("Timer", opcoes, Box::new(|cc| Ok(Box::new(TimerApp::new(cc)))))
}
