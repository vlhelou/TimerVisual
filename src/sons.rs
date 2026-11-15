//! Sons embutidos no executável, tocados de forma assíncrona via `PlaySoundW` (winmm).

pub struct Som {
    pub nome: &'static str,
    dados: &'static [u8],
}

pub static SONS: &[Som] = &[
    Som { nome: "Minuto1", dados: include_bytes!("../Sons/Minuto1.wav") },
    Som { nome: "Minuto2", dados: include_bytes!("../Sons/Minuto2.wav") },
    Som { nome: "Minuto3", dados: include_bytes!("../Sons/Minuto3.wav") },
    Som { nome: "Minuto4", dados: include_bytes!("../Sons/Minuto4.wav") },
    Som { nome: "Vela5", dados: include_bytes!("../Sons/Vela5.wav") },
    Som { nome: "Vela15", dados: include_bytes!("../Sons/Vela15.wav") },
];

/// Toca o som pelo nome. Retorna `false` se o som não existe ou não pôde ser tocado.
pub fn tocar(nome: &str) -> bool {
    SONS.iter().find(|s| s.nome == nome).is_some_and(|som| plataforma::tocar(som.dados))
}

pub fn parar() {
    plataforma::parar();
}

#[cfg(windows)]
mod plataforma {
    use std::ffi::c_void;

    const SND_ASYNC: u32 = 0x0001;
    const SND_NODEFAULT: u32 = 0x0002;
    const SND_MEMORY: u32 = 0x0004;

    #[link(name = "winmm")]
    unsafe extern "system" {
        fn PlaySoundW(psz_sound: *const u16, hmod: *mut c_void, fdw_sound: u32) -> i32;
    }

    pub fn tocar(dados: &'static [u8]) -> bool {
        // SAFETY: com SND_MEMORY o ponteiro aponta para um WAV completo em memória;
        // os dados são 'static, então continuam válidos durante a reprodução assíncrona.
        unsafe {
            PlaySoundW(
                dados.as_ptr().cast(),
                std::ptr::null_mut(),
                SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
            ) != 0
        }
    }

    pub fn parar() {
        // SAFETY: ponteiro nulo interrompe qualquer som em reprodução.
        unsafe {
            PlaySoundW(std::ptr::null(), std::ptr::null_mut(), 0);
        }
    }
}

#[cfg(not(windows))]
mod plataforma {
    pub fn tocar(_dados: &'static [u8]) -> bool {
        false
    }
    pub fn parar() {}
}

#[cfg(all(test, windows))]
mod testes {
    #[test]
    fn todos_os_sons_tocam() {
        for som in super::SONS {
            assert!(super::tocar(som.nome), "falha ao tocar {}", som.nome);
            super::parar();
        }
        assert!(!super::tocar("Inexistente"));
    }
}
