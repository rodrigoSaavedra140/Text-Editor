//! Host de extensiones de Karkinos (ADR-001, decisión 1), fase 1.
//!
//! Lee frames de stdin y escribe frames en stdout con
//! `karkinos-exthost-protocol`. En esta fase solo responde al handshake, al
//! ping y al apagado; todavía no hay motor de JavaScript.
//!
//! El despacho está separado del transporte: [`Host::handle`] transforma un
//! mensaje en su respuesta y [`run`] es el bucle de E/S. La fase 2 sustituirá
//! `run` por un bucle de eventos (cola de macrotareas) que siga llamando a
//! `handle` para los mensajes del editor.

use karkinos_exthost_protocol::{
    error_code, read_frame_into, write_frame, Body, Message, ProtocolError, PROTOCOL_VERSION,
};
use std::io::{Read, Write};

/// Estado del host y despacho de mensajes.
pub struct Host {
    host_pid: u32,
    exit_requested: bool,
}

impl Host {
    /// `host_pid` es el pid que se anuncia en `HelloOk`
    /// (`std::process::id()` en el binario).
    pub fn new(host_pid: u32) -> Self {
        Self {
            host_pid,
            exit_requested: false,
        }
    }

    /// Procesa un mensaje entrante y devuelve la respuesta, si la hay.
    pub fn handle(&mut self, msg: Message) -> Option<Message> {
        let Message::Request { id, body } = msg else {
            // Fase 1: el editor todavía no envía respuestas ni notificaciones
            // que el host deba atender.
            return None;
        };
        let reply = match body {
            Body::Hello {
                protocol_version, ..
            } if protocol_version == PROTOCOL_VERSION => Body::HelloOk {
                protocol_version: PROTOCOL_VERSION,
                host_pid: self.host_pid,
            },
            Body::Hello {
                protocol_version, ..
            } => Body::Error {
                code: error_code::UNSUPPORTED_PROTOCOL_VERSION,
                message: format!(
                    "unsupported protocol version {protocol_version}; this host speaks {PROTOCOL_VERSION}"
                ),
            },
            Body::Ping { nonce } => Body::Pong { nonce },
            Body::Shutdown => {
                self.exit_requested = true;
                Body::ShutdownOk
            }
            other => Body::Error {
                code: error_code::UNEXPECTED_REQUEST,
                message: format!("unexpected request body {other:?}"),
            },
        };
        Some(Message::Response { id, body: reply })
    }

    /// `true` después de responder a `Shutdown`.
    pub fn should_exit(&self) -> bool {
        self.exit_requested
    }
}

/// Bucle de E/S: lee frames de `input`, responde en `output` (un `flush` por
/// frame) y termina con `Ok` tras `Shutdown` o en EOF. Un frame que no
/// decodifica se registra en stderr y se salta; un flujo roto devuelve `Err`.
///
/// `input` y `output` deberían ir envueltos en `BufReader`/`BufWriter`.
pub fn run(host: &mut Host, mut input: impl Read, mut output: impl Write) -> Result<(), ProtocolError> {
    let mut buf = Vec::new();
    loop {
        let msg = match read_frame_into(&mut input, &mut buf) {
            Ok(Some(msg)) => msg,
            Ok(None) => return Ok(()),
            Err(e) if !e.is_stream_fatal() => {
                eprintln!("karkinos-exthost: skipping undecodable frame: {e}");
                continue;
            }
            Err(e) => return Err(e),
        };
        if let Some(reply) = host.handle(msg) {
            write_frame(&mut output, &reply)?;
        }
        if host.should_exit() {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests;
