use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::ExitCode;
use std::time::Duration;

use crate::config::Config;

/// Contrôle de santé Docker : l'image `scratch` n'a ni curl ni wget.
pub fn run(config: &Config) -> ExitCode {
    match probe(config) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Horizon ne répond pas : {e}");
            ExitCode::FAILURE
        }
    }
}

fn probe(config: &Config) -> Result<(), String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], config.port));
    let timeout = Duration::from_secs(5);
    let mut stream = TcpStream::connect_timeout(&addr, timeout).map_err(|e| e.to_string())?;
    stream.set_read_timeout(Some(timeout)).map_err(|e| e.to_string())?;
    stream.set_write_timeout(Some(timeout)).map_err(|e| e.to_string())?;
    let request = format!(
        "GET {}api/health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        config.base_path
    );
    stream.write_all(request.as_bytes()).map_err(|e| e.to_string())?;

    let mut head = [0u8; 12];
    stream.read_exact(&mut head).map_err(|e| e.to_string())?;
    let status_line = String::from_utf8_lossy(&head);
    if status_line.starts_with("HTTP/1.1 200") || status_line.starts_with("HTTP/1.0 200") {
        Ok(())
    } else {
        Err(format!("réponse inattendue « {} »", status_line.trim()))
    }
}
