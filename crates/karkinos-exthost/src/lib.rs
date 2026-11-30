//! Host de extensiones de Karkinos (ADR-001, decisión 1).
//!
//! Lee frames de stdin y escribe frames en stdout con
//! `karkinos-exthost-protocol`. Fase 1: handshake, ping y apagado. Fase 2:
//! runtime de JavaScript (QuickJS vía `rquickjs`, decisiones 2, 5 y 6) con
//! `require` CommonJS, built-ins mínimos, caché de bytecode y watchdog.
//!
//! El despacho está separado del transporte: [`Host::handle`] transforma un
//! mensaje en cero o más mensajes de salida (respuesta más notificaciones
//! `Log`) y [`run`] es el bucle de E/S. Cada request es una macrotarea: se
//! ejecuta con su presupuesto de tiempo y después se vacía la cola de
//! microtareas.

mod engine;
mod resolve;
mod sha256;

pub use engine::RuntimeStats;
pub use sha256::{sha256, sha256_hex};

use karkinos_exthost_protocol::{
    error_code, read_frame_into, write_frame, Body, Message, ProtocolError, PROTOCOL_VERSION,
};
use std::io::{Read, Write};
use std::time::Duration;

/// Límites del runtime de JavaScript.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostConfig {
    /// Memoria máxima del runtime de QuickJS, en bytes (256 MiB por defecto).
    pub memory_limit: usize,
    /// Tiempo máximo de una macrotarea, microtareas incluidas (2 s por defecto).
    pub macrotask_timeout: Duration,
}

impl Default for HostConfig {
    fn default() -> Self {
        Self {
            memory_limit: 256 * 1024 * 1024,
            macrotask_timeout: Duration::from_secs(2),
        }
    }
}

/// Estado del host y despacho de mensajes.
pub struct Host {
    host_pid: u32,
    exit_requested: bool,
    config: HostConfig,
    /// El runtime se crea en la primera `LoadExtension`: el handshake y el
    /// ping no pagan el arranque de QuickJS.
    engine: Option<engine::Engine>,
}

impl Host {
    /// `host_pid` es el pid que se anuncia en `HelloOk`
    /// (`std::process::id()` en el binario).
    pub fn new(host_pid: u32) -> Self {
        Self::with_config(host_pid, HostConfig::default())
    }

    pub fn with_config(host_pid: u32, config: HostConfig) -> Self {
        Self {
            host_pid,
            exit_requested: false,
            config,
            engine: None,
        }
    }

    /// Procesa un mensaje entrante y añade a `out` lo que hay que enviar: las
    /// notificaciones `Log` producidas mientras tanto y, si era un request, su
    /// respuesta (siempre la última).
    pub fn handle(&mut self, msg: Message, out: &mut Vec<Message>) {
        let Message::Request { id, body } = msg else {
            // El editor todavía no envía respuestas ni notificaciones que el
            // host deba atender.
            return;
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
            Body::LoadExtension {
                id: ext_id,
                dir,
                main,
                cache_dir,
            } => match self.engine() {
                Ok(engine) => {
                    let reply = engine.load_extension(&ext_id, &dir, &main, &cache_dir);
                    engine.drain_logs(out);
                    match reply {
                        Ok(()) => Body::ExtensionLoaded { id: ext_id },
                        Err(e) => e.into_body(),
                    }
                }
                Err(body) => body,
            },
            Body::Activate { id: ext_id } => match self.engine.as_mut() {
                Some(engine) => {
                    let reply = engine.activate(&ext_id);
                    engine.drain_logs(out);
                    match reply {
                        Ok(millis) => Body::Activated { id: ext_id, millis },
                        Err(e) => e.into_body(),
                    }
                }
                None => engine::unknown_extension(&ext_id).into_body(),
            },
            other => Body::Error {
                code: error_code::UNEXPECTED_REQUEST,
                message: format!("unexpected request body {other:?}"),
            },
        };
        out.push(Message::Response { id, body: reply });
    }

    /// Crea el runtime la primera vez que se necesita.
    fn engine(&mut self) -> Result<&mut engine::Engine, Body> {
        if self.engine.is_none() {
            let engine = engine::Engine::new(self.config).map_err(|e| e.into_body())?;
            self.engine = Some(engine);
        }
        Ok(self.engine.as_mut().expect("just created"))
    }

    /// Contadores del runtime (ceros si todavía no se creó).
    pub fn runtime_stats(&self) -> RuntimeStats {
        self.engine
            .as_ref()
            .map(engine::Engine::stats)
            .unwrap_or_default()
    }

    /// `true` después de responder a `Shutdown`.
    pub fn should_exit(&self) -> bool {
        self.exit_requested
    }
}

/// Bucle de E/S: lee frames de `input`, escribe en `output` lo que produce
/// [`Host::handle`] (un `flush` por frame) y termina con `Ok` tras `Shutdown`
/// o en EOF. Un frame que no decodifica se registra en stderr y se salta; un
/// flujo roto devuelve `Err`.
///
/// `input` y `output` deberían ir envueltos en `BufReader`/`BufWriter`.
pub fn run(
    host: &mut Host,
    mut input: impl Read,
    mut output: impl Write,
) -> Result<(), ProtocolError> {
    let mut buf = Vec::new();
    let mut outbox = Vec::new();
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
        host.handle(msg, &mut outbox);
        for reply in outbox.drain(..) {
            write_frame(&mut output, &reply)?;
        }
        if host.should_exit() {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests;
