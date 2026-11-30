//! Binario `karkinos-exthost`. Stdout es exclusivo del protocolo; los logs van
//! a stderr.
//!
//! `KARKINOS_EXTHOST_MEMORY_MB` cambia el límite de memoria del runtime de
//! JavaScript (256 MiB por defecto).

use std::io::{self, BufReader, BufWriter};
use std::process::ExitCode;

fn main() -> ExitCode {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let input = BufReader::with_capacity(64 * 1024, stdin.lock());
    let output = BufWriter::with_capacity(64 * 1024, stdout.lock());
    let mut config = karkinos_exthost::HostConfig::default();
    if let Ok(value) = std::env::var("KARKINOS_EXTHOST_MEMORY_MB") {
        match value.trim().parse::<usize>() {
            Ok(mb) if mb > 0 => config.memory_limit = mb.saturating_mul(1024 * 1024),
            _ => {
                eprintln!("karkinos-exthost: ignoring invalid KARKINOS_EXTHOST_MEMORY_MB={value:?}")
            }
        }
    }
    let mut host = karkinos_exthost::Host::with_config(std::process::id(), config);
    match karkinos_exthost::run(&mut host, input, output) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("karkinos-exthost: {e}");
            ExitCode::FAILURE
        }
    }
}
