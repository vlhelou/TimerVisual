//! Cliente NTP simples (mesma lógica da versão C#, com timeout).

use std::io;
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const SERVIDORES: &[&str] = &[
    "a.ntp.br",
    "d.st1.ntp.br",
    "pool.ntp.org",
    "200.20.186.94",
    "time.windows.com",
    "time.google.com",
    "time.aws.com",
];

/// Segundos entre 1900-01-01 (época NTP) e 1970-01-01 (época Unix).
const NTP_PARA_UNIX: f64 = 2_208_988_800.0;

/// Instante atual do relógio local em segundos Unix (com fração).
pub fn agora_local() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// Retorna a diferença em segundos (NTP - relógio local).
pub fn obter_diferenca(servidor: &str, timeout: Duration) -> io::Result<f64> {
    let endereco: SocketAddr = (servidor, 123)
        .to_socket_addrs()?
        .find(SocketAddr::is_ipv4)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "sem endereço IPv4"))?;

    let mut dados = [0u8; 48];
    dados[0] = 0x1B; // LI = 0, VN = 3, Mode = 3 (cliente)

    let socket = UdpSocket::bind("0.0.0.0:0")?;
    socket.set_read_timeout(Some(timeout))?;
    socket.set_write_timeout(Some(timeout))?;
    socket.connect(endereco)?;

    let enviado = agora_local();
    socket.send(&dados)?;
    let n = socket.recv(&mut dados)?;
    let recebido = agora_local();
    if n < 48 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "resposta NTP curta"));
    }

    let int_part = u32::from_be_bytes([dados[40], dados[41], dados[42], dados[43]]) as u64;
    let frac_part = u32::from_be_bytes([dados[44], dados[45], dados[46], dados[47]]) as u64;
    let ms = int_part * 1000 + frac_part * 1000 / 0x1_0000_0000;

    let hora_ntp = ms as f64 / 1000.0 - NTP_PARA_UNIX;
    let meio = enviado + (recebido - enviado) / 2.0; // compensa a latência
    Ok(hora_ntp - meio)
}
