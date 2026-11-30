//! Binario `karkinos-exthost`. Stdout es exclusivo del protocolo; los logs van
//! a stderr.

use std::io::{self, BufReader, BufWriter};
use std::process::ExitCode;

fn main() -> ExitCode {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let input = BufReader::with_capacity(64 * 1024, stdin.lock());
    let output = BufWriter::with_capacity(64 * 1024, stdout.lock());
    let mut host = karkinos_exthost::Host::new(std::process::id());
    match karkinos_exthost::run(&mut host, input, output) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("karkinos-exthost: {e}");
            ExitCode::FAILURE
        }
    }
}
