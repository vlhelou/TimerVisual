//! Barra de progresso desenhada à mão: cor customizável, gradiente vertical e texto central.

use eframe::egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Rect, Sense, Shape, Ui, Vec2,
    epaint::{Mesh, RectShape, TessellationOptions, Tessellator},
};

const FUNDO_BARRA: Color32 = Color32::from_rgb(45, 45, 52);
const RAIO: f32 = 8.0;

/// Desenha a barra ocupando toda a largura disponível. `valor` entre 0 e 1.
pub fn barra(ui: &mut Ui, valor: f64, cor: Color32, texto: &str, altura: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), altura), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter();

    painter.rect_filled(rect, raio(rect), FUNDO_BARRA);

    let largura = (rect.width() * valor.clamp(0.0, 1.0) as f32).round();
    if largura > 2.0 {
        let r = Rect::from_min_size(rect.min, Vec2::new(largura, rect.height()));
        let mesh = gradiente(ui.ctx().pixels_per_point(), r, clarear(cor, 0.3), cor);
        painter.add(Shape::mesh(mesh));
    }

    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        texto,
        FontId::new(12.0, FontFamily::Name("bold".into())),
        Color32::WHITE,
    );
}

fn raio(r: Rect) -> CornerRadius {
    let d = (RAIO * 2.0).min(r.width()).min(r.height());
    CornerRadius::same((d / 2.0) as u8)
}

/// Retângulo arredondado com gradiente vertical (topo → base), com anti-aliasing.
fn gradiente(pixels_per_point: f32, r: Rect, topo: Color32, base: Color32) -> Mesh {
    let forma = RectShape::filled(r, raio(r), Color32::WHITE);
    let mut tess = Tessellator::new(pixels_per_point, TessellationOptions::default(), [1, 1], vec![]);
    let mut mesh = Mesh::default();
    tess.tessellate_rect(&forma, &mut mesh);
    for v in &mut mesh.vertices {
        let t = ((v.pos.y - r.top()) / r.height()).clamp(0.0, 1.0);
        let c = topo.lerp_to_gamma(base, t);
        // Os vértices da borda (feathering) vêm com alfa reduzido: preserva essa cobertura.
        v.color = c.gamma_multiply_u8(v.color.a());
    }
    mesh
}

/// Aproxima `ControlPaint.Light`: mistura a cor com branco.
fn clarear(c: Color32, fator: f32) -> Color32 {
    c.lerp_to_gamma(Color32::WHITE, fator * 0.6)
}

