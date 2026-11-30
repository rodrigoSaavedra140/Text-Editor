//! Protocolo binario entre Karkinos y su host de extensiones (`karkinos-exthost`).
//!
//! ADR-001, decisión 3: frames con prefijo de longitud `u32` little-endian
//! seguidos del payload, sin JSON ni dependencias. El codec está escrito a mano
//! para que los mensajes pequeños (ping, respuestas) no reserven memoria al
//! codificar y solo reserven el payload exacto al decodificar.
//!
//! Formato del payload:
//! - `u8` tag de mensaje (`Request` = 1, `Response` = 2, `Notification` = 3);
//! - `u32` id, solo en `Request` y `Response`;
//! - `u8` tag de cuerpo y sus campos en orden de declaración.
//!
//! Enteros en little-endian; strings como `u32` de longitud más bytes UTF-8.
//! Toda entrada malformada, truncada o demasiado grande devuelve `Err`; el
//! decodificador nunca entra en pánico.

use std::fmt;
use std::io::{self, Read, Write};

/// Versión del protocolo que hablan este editor y este host.
pub const PROTOCOL_VERSION: u32 = 1;

/// Tamaño máximo de un payload (64 MiB). Una longitud declarada mayor se
/// rechaza antes de reservar memoria.
pub const MAX_FRAME_LEN: u32 = 64 * 1024 * 1024;

/// Códigos de `Body::Error`.
pub mod error_code {
    /// El `Hello` pide una versión de protocolo que el host no habla.
    pub const UNSUPPORTED_PROTOCOL_VERSION: u32 = 1;
    /// El host recibió un request cuyo cuerpo no es una petición válida.
    pub const UNEXPECTED_REQUEST: u32 = 2;
    /// Una macrotarea de JavaScript superó su presupuesto de tiempo (2 s) y el
    /// watchdog la detuvo.
    pub const TIMEOUT: u32 = 3;
    /// `LoadExtension` falló: ruta inválida, `require` fuera del directorio de
    /// la extensión, error de sintaxis o excepción al evaluar el módulo.
    pub const LOAD_FAILED: u32 = 4;
    /// `activate(context)` lanzó una excepción, su promesa fue rechazada o
    /// nunca se resolvió.
    pub const ACTIVATION_FAILED: u32 = 5;
    /// `Activate` nombra una extensión que no se cargó.
    pub const UNKNOWN_EXTENSION: u32 = 6;
}

/// Niveles de `Body::Log` (uno por método de `console`).
pub mod log_level {
    pub const LOG: u8 = 0;
    pub const INFO: u8 = 1;
    pub const WARN: u8 = 2;
    pub const ERROR: u8 = 3;
}

const MSG_REQUEST: u8 = 1;
const MSG_RESPONSE: u8 = 2;
const MSG_NOTIFICATION: u8 = 3;

const BODY_HELLO: u8 = 1;
const BODY_HELLO_OK: u8 = 2;
const BODY_PING: u8 = 3;
const BODY_PONG: u8 = 4;
const BODY_SHUTDOWN: u8 = 5;
const BODY_SHUTDOWN_OK: u8 = 6;
const BODY_ERROR: u8 = 7;
// Fase 2 (runtime de JavaScript). Los tags anteriores no cambian.
const BODY_LOAD_EXTENSION: u8 = 8;
const BODY_EXTENSION_LOADED: u8 = 9;
const BODY_ACTIVATE: u8 = 10;
const BODY_ACTIVATED: u8 = 11;
const BODY_LOG: u8 = 12;

/// Primera reserva al leer un payload grande; luego crece de forma geométrica
/// a medida que llegan bytes, sin superar nunca la longitud declarada.
const READ_CHUNK: usize = 64 * 1024;

/// Contenido de un mensaje.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    Hello {
        protocol_version: u32,
        client: String,
    },
    HelloOk {
        protocol_version: u32,
        host_pid: u32,
    },
    Ping {
        nonce: u64,
    },
    Pong {
        nonce: u64,
    },
    Shutdown,
    ShutdownOk,
    Error {
        code: u32,
        message: String,
    },
    /// Carga (evalúa) el módulo principal de una extensión. `dir` es su
    /// directorio desempaquetado, `main` la ruta del módulo relativa a `dir` y
    /// `cache_dir` el directorio de bytecode (vacío: sin caché).
    LoadExtension {
        id: String,
        dir: String,
        main: String,
        cache_dir: String,
    },
    ExtensionLoaded {
        id: String,
    },
    /// Llama a `activate(context)` del módulo principal ya cargado.
    Activate {
        id: String,
    },
    /// `millis` es la duración de la activación, microtareas incluidas.
    Activated {
        id: String,
        millis: u32,
    },
    /// Notificación del host con la salida de `console` (ver [`log_level`]).
    Log {
        level: u8,
        message: String,
    },
}

/// Un mensaje del protocolo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    Request { id: u32, body: Body },
    Response { id: u32, body: Body },
    Notification { body: Body },
}

/// Error al leer, decodificar o codificar un frame.
#[derive(Debug)]
pub enum ProtocolError {
    /// Error de E/S del flujo subyacente.
    Io(io::Error),
    /// El flujo terminó a mitad de un frame (cabecera o payload).
    Truncated,
    /// La longitud declarada (o codificada) supera [`MAX_FRAME_LEN`].
    FrameTooLarge(u32),
    /// El payload termina antes de lo que exigen sus campos.
    PayloadTooShort,
    UnknownMessageTag(u8),
    UnknownBodyTag(u8),
    InvalidUtf8,
    /// El payload tiene bytes después del último campo.
    TrailingBytes,
}

impl ProtocolError {
    /// `true` si el flujo quedó desincronizado y no se puede seguir leyendo.
    /// Los errores de decodificación ocurren tras consumir el frame completo,
    /// así que el siguiente frame sigue siendo legible.
    pub fn is_stream_fatal(&self) -> bool {
        matches!(
            self,
            ProtocolError::Io(_) | ProtocolError::Truncated | ProtocolError::FrameTooLarge(_)
        )
    }
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProtocolError::Io(e) => write!(f, "I/O error: {e}"),
            ProtocolError::Truncated => f.write_str("stream ended in the middle of a frame"),
            ProtocolError::FrameTooLarge(n) => {
                write!(
                    f,
                    "frame of {n} bytes exceeds the {MAX_FRAME_LEN}-byte limit"
                )
            }
            ProtocolError::PayloadTooShort => f.write_str("payload ends before its fields"),
            ProtocolError::UnknownMessageTag(t) => write!(f, "unknown message tag {t}"),
            ProtocolError::UnknownBodyTag(t) => write!(f, "unknown body tag {t}"),
            ProtocolError::InvalidUtf8 => f.write_str("string is not valid UTF-8"),
            ProtocolError::TrailingBytes => f.write_str("payload has trailing bytes"),
        }
    }
}

impl std::error::Error for ProtocolError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ProtocolError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for ProtocolError {
    fn from(e: io::Error) -> Self {
        ProtocolError::Io(e)
    }
}

// ---------------------------------------------------------------------------
// Codificación
// ---------------------------------------------------------------------------

/// Longitud exacta en bytes del payload de `msg` (sin la cabecera de 4 bytes).
pub fn encoded_len(msg: &Message) -> usize {
    let (header, body) = match msg {
        Message::Request { body, .. } | Message::Response { body, .. } => (1 + 4, body),
        Message::Notification { body } => (1, body),
    };
    header + 1 + body_fields_len(body)
}

fn body_fields_len(body: &Body) -> usize {
    match body {
        Body::Hello { client, .. } => 4 + 4 + client.len(),
        Body::HelloOk { .. } => 4 + 4,
        Body::Ping { .. } | Body::Pong { .. } => 8,
        Body::Shutdown | Body::ShutdownOk => 0,
        Body::Error { message, .. } => 4 + 4 + message.len(),
        Body::LoadExtension {
            id,
            dir,
            main,
            cache_dir,
        } => 4 * 4 + id.len() + dir.len() + main.len() + cache_dir.len(),
        Body::ExtensionLoaded { id } | Body::Activate { id } => 4 + id.len(),
        Body::Activated { id, .. } => 4 + id.len() + 4,
        Body::Log { message, .. } => 1 + 4 + message.len(),
    }
}

/// Añade el payload de `msg` a `out` (sin cabecera de longitud).
pub fn encode_payload(msg: &Message, out: &mut Vec<u8>) -> Result<(), ProtocolError> {
    let len = checked_frame_len(msg)?;
    out.reserve(len as usize);
    encode_to(msg, out)?;
    Ok(())
}

/// Escribe un frame completo (longitud + payload) y hace un único `flush`.
///
/// Escribe campo a campo sin buffer intermedio: `w` debería ser un
/// `BufWriter` para que el frame salga en una sola llamada al sistema.
pub fn write_frame(w: &mut impl Write, msg: &Message) -> io::Result<()> {
    let len = checked_frame_len(msg)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.to_string()))?;
    w.write_all(&len.to_le_bytes())?;
    encode_to(msg, w)?;
    w.flush()
}

fn checked_frame_len(msg: &Message) -> Result<u32, ProtocolError> {
    let len = encoded_len(msg);
    match u32::try_from(len) {
        Ok(n) if n <= MAX_FRAME_LEN => Ok(n),
        _ => Err(ProtocolError::FrameTooLarge(
            u32::try_from(len).unwrap_or(u32::MAX),
        )),
    }
}

fn encode_to(msg: &Message, w: &mut impl Write) -> io::Result<()> {
    let body = match msg {
        Message::Request { id, body } => {
            w.write_all(&[MSG_REQUEST])?;
            w.write_all(&id.to_le_bytes())?;
            body
        }
        Message::Response { id, body } => {
            w.write_all(&[MSG_RESPONSE])?;
            w.write_all(&id.to_le_bytes())?;
            body
        }
        Message::Notification { body } => {
            w.write_all(&[MSG_NOTIFICATION])?;
            body
        }
    };
    match body {
        Body::Hello {
            protocol_version,
            client,
        } => {
            w.write_all(&[BODY_HELLO])?;
            w.write_all(&protocol_version.to_le_bytes())?;
            write_str(w, client)
        }
        Body::HelloOk {
            protocol_version,
            host_pid,
        } => {
            w.write_all(&[BODY_HELLO_OK])?;
            w.write_all(&protocol_version.to_le_bytes())?;
            w.write_all(&host_pid.to_le_bytes())
        }
        Body::Ping { nonce } => {
            w.write_all(&[BODY_PING])?;
            w.write_all(&nonce.to_le_bytes())
        }
        Body::Pong { nonce } => {
            w.write_all(&[BODY_PONG])?;
            w.write_all(&nonce.to_le_bytes())
        }
        Body::Shutdown => w.write_all(&[BODY_SHUTDOWN]),
        Body::ShutdownOk => w.write_all(&[BODY_SHUTDOWN_OK]),
        Body::Error { code, message } => {
            w.write_all(&[BODY_ERROR])?;
            w.write_all(&code.to_le_bytes())?;
            write_str(w, message)
        }
        Body::LoadExtension {
            id,
            dir,
            main,
            cache_dir,
        } => {
            w.write_all(&[BODY_LOAD_EXTENSION])?;
            write_str(w, id)?;
            write_str(w, dir)?;
            write_str(w, main)?;
            write_str(w, cache_dir)
        }
        Body::ExtensionLoaded { id } => {
            w.write_all(&[BODY_EXTENSION_LOADED])?;
            write_str(w, id)
        }
        Body::Activate { id } => {
            w.write_all(&[BODY_ACTIVATE])?;
            write_str(w, id)
        }
        Body::Activated { id, millis } => {
            w.write_all(&[BODY_ACTIVATED])?;
            write_str(w, id)?;
            w.write_all(&millis.to_le_bytes())
        }
        Body::Log { level, message } => {
            w.write_all(&[BODY_LOG, *level])?;
            write_str(w, message)
        }
    }
}

fn write_str(w: &mut impl Write, s: &str) -> io::Result<()> {
    // `checked_frame_len` ya garantizó que el frame completo cabe en `u32`.
    w.write_all(&(s.len() as u32).to_le_bytes())?;
    w.write_all(s.as_bytes())
}

// ---------------------------------------------------------------------------
// Decodificación
// ---------------------------------------------------------------------------

/// Decodifica un payload completo (sin cabecera). Rechaza bytes sobrantes.
pub fn decode_payload(bytes: &[u8]) -> Result<Message, ProtocolError> {
    let mut c = SliceCursor { bytes, pos: 0 };
    let msg = match c.u8()? {
        MSG_REQUEST => {
            let id = c.u32()?;
            Message::Request {
                id,
                body: decode_body(&mut c)?,
            }
        }
        MSG_RESPONSE => {
            let id = c.u32()?;
            Message::Response {
                id,
                body: decode_body(&mut c)?,
            }
        }
        MSG_NOTIFICATION => Message::Notification {
            body: decode_body(&mut c)?,
        },
        tag => return Err(ProtocolError::UnknownMessageTag(tag)),
    };
    if c.pos != bytes.len() {
        return Err(ProtocolError::TrailingBytes);
    }
    Ok(msg)
}

fn decode_body(c: &mut SliceCursor<'_>) -> Result<Body, ProtocolError> {
    Ok(match c.u8()? {
        BODY_HELLO => Body::Hello {
            protocol_version: c.u32()?,
            client: c.string()?,
        },
        BODY_HELLO_OK => Body::HelloOk {
            protocol_version: c.u32()?,
            host_pid: c.u32()?,
        },
        BODY_PING => Body::Ping { nonce: c.u64()? },
        BODY_PONG => Body::Pong { nonce: c.u64()? },
        BODY_SHUTDOWN => Body::Shutdown,
        BODY_SHUTDOWN_OK => Body::ShutdownOk,
        BODY_ERROR => Body::Error {
            code: c.u32()?,
            message: c.string()?,
        },
        BODY_LOAD_EXTENSION => Body::LoadExtension {
            id: c.string()?,
            dir: c.string()?,
            main: c.string()?,
            cache_dir: c.string()?,
        },
        BODY_EXTENSION_LOADED => Body::ExtensionLoaded { id: c.string()? },
        BODY_ACTIVATE => Body::Activate { id: c.string()? },
        BODY_ACTIVATED => Body::Activated {
            id: c.string()?,
            millis: c.u32()?,
        },
        BODY_LOG => Body::Log {
            level: c.u8()?,
            message: c.string()?,
        },
        tag => return Err(ProtocolError::UnknownBodyTag(tag)),
    })
}

/// Lector con límites comprobados sobre un slice: nunca indexa fuera de rango.
struct SliceCursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> SliceCursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], ProtocolError> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&end| end <= self.bytes.len())
            .ok_or(ProtocolError::PayloadTooShort)?;
        let out = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(out)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], ProtocolError> {
        let mut out = [0u8; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8, ProtocolError> {
        Ok(self.array::<1>()?[0])
    }

    fn u32(&mut self) -> Result<u32, ProtocolError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    fn u64(&mut self) -> Result<u64, ProtocolError> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    fn string(&mut self) -> Result<String, ProtocolError> {
        let len = self.u32()? as usize;
        let raw = self.take(len)?;
        std::str::from_utf8(raw)
            .map(str::to_owned)
            .map_err(|_| ProtocolError::InvalidUtf8)
    }
}

// ---------------------------------------------------------------------------
// Lectura de frames
// ---------------------------------------------------------------------------

/// Lee un frame. `Ok(None)` indica EOF limpio (en el límite entre frames).
pub fn read_frame(r: &mut impl Read) -> Result<Option<Message>, ProtocolError> {
    let mut buf = Vec::new();
    read_frame_into(r, &mut buf)
}

/// Igual que [`read_frame`], pero reutiliza `buf` para el payload: un bucle de
/// lectura no reserva memoria por frame una vez que el buffer alcanzó su
/// tamaño de trabajo.
pub fn read_frame_into(
    r: &mut impl Read,
    buf: &mut Vec<u8>,
) -> Result<Option<Message>, ProtocolError> {
    let mut header = [0u8; 4];
    match read_full(r, &mut header)? {
        0 => return Ok(None),
        4 => {}
        _ => return Err(ProtocolError::Truncated),
    }
    let declared = u32::from_le_bytes(header);
    if declared > MAX_FRAME_LEN {
        return Err(ProtocolError::FrameTooLarge(declared));
    }
    let len = declared as usize;

    buf.clear();
    // Crece por tramos: una longitud declarada grande sin datos detrás no
    // reserva 64 MiB de golpe, y la capacidad nunca supera `len` por este
    // camino.
    while buf.len() < len {
        let filled = buf.len();
        let target = if buf.capacity() >= len {
            len
        } else {
            len.min(buf.capacity().max(READ_CHUNK / 2) * 2)
        };
        if buf.capacity() < target {
            buf.reserve_exact(target - filled);
        }
        buf.resize(target, 0);
        let got = read_full(r, &mut buf[filled..target])?;
        if got < target - filled {
            return Err(ProtocolError::Truncated);
        }
    }
    decode_payload(buf).map(Some)
}

/// Llena `buf` hasta EOF; devuelve cuántos bytes leyó.
fn read_full(r: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match r.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}

#[cfg(test)]
mod tests;
