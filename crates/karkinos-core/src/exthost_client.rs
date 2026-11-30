//! Cliente del host de extensiones del lado del editor (ADR-001, decisión 8).
//!
//! Es dueño del proceso `karkinos-exthost` y nunca bloquea el hilo de la UI:
//! - `request` encola el mensaje en un canal; un hilo escritor lo codifica y lo
//!   escribe en el stdin del host con un `BufWriter` (un `flush` por frame).
//!   Así un host colgado con la tubería llena no puede congelar un frame.
//! - Un hilo lector decodifica los frames del stdout del host hacia otro canal,
//!   que la UI vacía en cada frame con `poll`, como los servicios LSP y de
//!   terminal. Si el stdout llega a EOF o trae un flujo inválido, el lector
//!   marca el cliente como muerto y guarda el motivo (`last_error`).
//! - Un hilo de stderr guarda las últimas [`STDERR_TAIL_LINES`] líneas de log
//!   del host (`stderr_tail`).
//! - `shutdown` (y `Drop`) piden el apagado, esperan como mucho
//!   [`SHUTDOWN_TIMEOUT`] y luego matan el proceso.

pub use karkinos_exthost_protocol as protocol;

use protocol::{read_frame_into, write_frame, Body, Message};
use std::ffi::OsStr;
use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, BufWriter, Read};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

/// Plazo máximo de espera de `shutdown` antes de matar el proceso.
pub const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(1);

/// Id con el que `poll` entrega las notificaciones (los requests empiezan en 1).
pub const NOTIFICATION_ID: u32 = 0;

const PIPE_BUFFER: usize = 64 * 1024;

/// Cuántas líneas del stderr del host guarda `stderr_tail` (S4, R4-002).
pub const STDERR_TAIL_LINES: usize = 200;

/// Largo máximo de una línea de stderr: una línea más larga se corta en
/// trozos, para que un host sin saltos de línea no agote la memoria.
const STDERR_LINE_MAX: u64 = 8 * 1024;

/// Bloquea un mutex aunque otro hilo haya entrado en pánico con él tomado:
/// los datos (un motivo y unas líneas de log) siguen siendo válidos.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Cómo terminó el proceso del host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShutdownStatus {
    /// Salió por sí mismo dentro del plazo.
    Exited(ExitStatus),
    /// No salió a tiempo y se mató.
    Killed,
}

/// Conexión con un proceso de host de extensiones.
pub struct ExtensionHostClient {
    child: Child,
    outbox: Option<Sender<Message>>,
    inbox: Receiver<Message>,
    next_id: u32,
    finished: Option<ShutdownStatus>,
    /// Motivo por el que el lector se detuvo; `Some` deja al cliente muerto.
    dead: Arc<Mutex<Option<String>>>,
    /// Últimas líneas del stderr del host.
    stderr_tail: Arc<Mutex<VecDeque<String>>>,
}

impl std::fmt::Debug for ExtensionHostClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExtensionHostClient")
            .field("pid", &self.child.id())
            .field("next_id", &self.next_id)
            .field("finished", &self.finished)
            .field("last_error", &self.last_error())
            .finish()
    }
}

impl ExtensionHostClient {
    /// Arranca el binario del host en `host_path`.
    pub fn spawn(host_path: impl AsRef<OsStr>) -> io::Result<Self> {
        Self::spawn_command(Command::new(host_path))
    }

    /// Arranca el host con un `Command` ya preparado (argumentos, entorno,
    /// directorio). Stdin y stdout se conectan al protocolo; stderr se
    /// captura en memoria (ver `stderr_tail`) para que los logs del host no
    /// ensucien la terminal del editor.
    pub fn spawn_command(mut cmd: Command) -> io::Result<Self> {
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        crate::platform::configure_background_command(&mut cmd);
        let mut child = cmd.spawn()?;
        let missing = |what| io::Error::other(format!("extension host {what} is not piped"));
        let stdin = child.stdin.take().ok_or_else(|| missing("stdin"))?;
        let stdout = child.stdout.take().ok_or_else(|| missing("stdout"))?;
        let stderr = child.stderr.take().ok_or_else(|| missing("stderr"))?;
        let dead = Arc::new(Mutex::new(None::<String>));
        let stderr_tail = Arc::new(Mutex::new(VecDeque::with_capacity(STDERR_TAIL_LINES)));

        let (outbox, to_write) = mpsc::channel::<Message>();
        let (received, inbox) = mpsc::channel::<Message>();

        let writer = thread::Builder::new()
            .name("exthost-writer".into())
            .spawn(move || {
                let mut w = BufWriter::with_capacity(PIPE_BUFFER, stdin);
                while let Ok(msg) = to_write.recv() {
                    if write_frame(&mut w, &msg).is_err() {
                        break;
                    }
                }
                // Al soltar `w` se cierra el stdin del host: EOF.
            });
        let reader_dead = Arc::clone(&dead);
        let reader = thread::Builder::new()
            .name("exthost-reader".into())
            .spawn(move || {
                let mut r = BufReader::with_capacity(PIPE_BUFFER, stdout);
                let mut buf = Vec::new();
                let reason = loop {
                    match read_frame_into(&mut r, &mut buf) {
                        Ok(Some(msg)) => {
                            // El cliente se soltó: nadie leerá el motivo.
                            if received.send(msg).is_err() {
                                return;
                            }
                        }
                        Ok(None) => break "extension host closed its stdout (EOF)".to_string(),
                        Err(e) if !e.is_stream_fatal() => {}
                        Err(e) => break format!("extension host stream is broken: {e}"),
                    }
                };
                *lock(&reader_dead) = Some(reason);
            });
        let tail = Arc::clone(&stderr_tail);
        let stderr_reader = thread::Builder::new()
            .name("exthost-stderr".into())
            .spawn(move || {
                let mut r = BufReader::new(stderr);
                let mut line = Vec::new();
                loop {
                    line.clear();
                    match (&mut r).take(STDERR_LINE_MAX).read_until(b'\n', &mut line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {}
                    }
                    let text = String::from_utf8_lossy(&line);
                    let text = text.trim_end_matches(['\n', '\r']).to_string();
                    let mut tail = lock(&tail);
                    if tail.len() == STDERR_TAIL_LINES {
                        tail.pop_front();
                    }
                    tail.push_back(text);
                }
            });
        if let Err(e) = writer.and(reader).and(stderr_reader) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }

        Ok(Self {
            child,
            outbox: Some(outbox),
            inbox,
            next_id: 1,
            finished: None,
            dead,
            stderr_tail,
        })
    }

    /// Pid del proceso del host.
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Envía un request sin bloquear y devuelve su id. Si el host ya terminó
    /// o el cliente está muerto, el mensaje se descarta; `is_running` lo
    /// indica.
    pub fn request(&mut self, body: Body) -> u32 {
        let id = self.take_id();
        if self.last_error().is_some() {
            return id;
        }
        if let Some(outbox) = &self.outbox {
            let _ = outbox.send(Message::Request { id, body });
        }
        id
    }

    /// Vacía sin bloquear los mensajes recibidos: `(id, body)` por respuesta y
    /// `(NOTIFICATION_ID, body)` por notificación.
    pub fn poll(&mut self) -> Vec<(u32, Body)> {
        let mut out = Vec::new();
        while let Ok(msg) = self.inbox.try_recv() {
            match msg {
                Message::Response { id, body } => out.push((id, body)),
                Message::Notification { body } => out.push((NOTIFICATION_ID, body)),
                // Fase 1: el host todavía no hace requests al editor.
                Message::Request { .. } => {}
            }
        }
        out
    }

    /// S4 (R4-001): por qué el lector se detuvo (EOF o un flujo inválido).
    /// `None` mientras el cliente esté vivo.
    pub fn last_error(&self) -> Option<String> {
        lock(&self.dead).clone()
    }

    /// S4 (R4-002): las últimas [`STDERR_TAIL_LINES`] líneas del stderr del
    /// host, de la más vieja a la más nueva, sin el salto de línea.
    pub fn stderr_tail(&self) -> Vec<String> {
        lock(&self.stderr_tail).iter().cloned().collect()
    }

    /// `true` mientras el proceso del host siga vivo y su stdout siga
    /// entregando frames válidos.
    pub fn is_running(&mut self) -> bool {
        self.finished.is_none()
            && self.last_error().is_none()
            && matches!(self.child.try_wait(), Ok(None))
    }

    /// Pide `Shutdown`, cierra el stdin del host y espera como mucho
    /// [`SHUTDOWN_TIMEOUT`]; si no salió, lo mata. Bloquea hasta un segundo,
    /// así que el editor debería llamarlo al cerrar, no en un frame normal.
    /// Es idempotente.
    pub fn shutdown(&mut self) -> io::Result<ShutdownStatus> {
        if let Some(status) = self.finished {
            return Ok(status);
        }
        let alive = self.last_error().is_none();
        if let Some(outbox) = self.outbox.take().filter(|_| alive) {
            let id = self.take_id();
            let _ = outbox.send(Message::Request {
                id,
                body: Body::Shutdown,
            });
            // Soltar el emisor termina el hilo escritor tras el último frame.
        }
        // Con el cliente muerto no se envía nada: soltar el emisor (arriba)
        // ya cierra el stdin del host, que es su señal de salida.
        let deadline = Instant::now() + SHUTDOWN_TIMEOUT;
        let mut nap = Duration::from_micros(100);
        let status = loop {
            if let Some(status) = self.child.try_wait()? {
                break ShutdownStatus::Exited(status);
            }
            let now = Instant::now();
            if now >= deadline {
                // Puede haber salido justo ahora: `kill` falla en ese caso y
                // `wait` recoge el estado igualmente.
                let _ = self.child.kill();
                self.child.wait()?;
                break ShutdownStatus::Killed;
            }
            thread::sleep(nap.min(deadline - now));
            nap = (nap * 2).min(Duration::from_millis(5));
        };
        self.finished = Some(status);
        Ok(status)
    }

    /// Siguiente id de request. Da la vuelta saltándose 0, reservado para
    /// notificaciones.
    fn take_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1).unwrap_or(1);
        id
    }
}

impl Drop for ExtensionHostClient {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    // S3: un binario inexistente devuelve Err en lugar de entrar en pánico.
    #[test]
    fn exthost_spawn_missing_binary_returns_err() {
        assert!(ExtensionHostClient::spawn("/nonexistent/karkinos-exthost").is_err());
    }

    // S3: `request` asigna ids crecientes desde 1 y no bloquea aunque el
    // proceso no responda; `poll` no bloquea y solo entrega respuestas.
    #[cfg(unix)]
    #[test]
    fn exthost_request_ids_increase_and_poll_never_blocks() {
        // `cat` devuelve los requests tal cual: `poll` debe ignorarlos.
        let mut client = ExtensionHostClient::spawn("cat").unwrap();
        let ids: Vec<u32> = (0..3)
            .map(|n| client.request(Body::Ping { nonce: n }))
            .collect();
        assert_eq!(ids, vec![1, 2, 3]);
        let start = Instant::now();
        std::thread::sleep(Duration::from_millis(50));
        assert!(client.poll().is_empty());
        assert!(start.elapsed() < Duration::from_millis(500));
        assert!(client.is_running());
        // `cat` termina al cerrarse su stdin: salida limpia, sin kill.
        match client.shutdown().unwrap() {
            ShutdownStatus::Exited(status) => assert!(status.success()),
            ShutdownStatus::Killed => panic!("cat should exit on EOF"),
        }
        assert!(!client.is_running());
    }

    // S3: un host que no responde se mata cuando vence el plazo de 1 s.
    #[cfg(unix)]
    #[test]
    fn exthost_shutdown_kills_unresponsive_host_after_timeout() {
        let mut cmd = Command::new("sleep");
        cmd.arg("30");
        let mut client = ExtensionHostClient::spawn_command(cmd).unwrap();
        let start = Instant::now();
        assert_eq!(client.shutdown().unwrap(), ShutdownStatus::Killed);
        let elapsed = start.elapsed();
        assert!(elapsed >= SHUTDOWN_TIMEOUT, "{elapsed:?}");
        assert!(elapsed < SHUTDOWN_TIMEOUT + Duration::from_millis(500), "{elapsed:?}");
        // Idempotente: una segunda llamada no espera otra vez.
        let again = Instant::now();
        assert_eq!(client.shutdown().unwrap(), ShutdownStatus::Killed);
        assert!(again.elapsed() < Duration::from_millis(50));
    }

    // S3: soltar el cliente sin `shutdown` también termina el proceso.
    #[cfg(unix)]
    #[test]
    fn exthost_drop_terminates_the_process() {
        let mut cmd = Command::new("sleep");
        cmd.arg("30");
        let client = ExtensionHostClient::spawn_command(cmd).unwrap();
        let pid = client.pid();
        let start = Instant::now();
        drop(client);
        assert!(start.elapsed() < SHUTDOWN_TIMEOUT + Duration::from_millis(500));
        // `kill -0` falla si el pid ya no existe (el hijo fue recogido con wait).
        let alive = Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success();
        assert!(!alive, "process {pid} still alive after drop");
    }

    /// Arranca un host falso escrito en `sh`.
    #[cfg(unix)]
    fn fake_host(script: &str) -> ExtensionHostClient {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", script]);
        ExtensionHostClient::spawn_command(cmd).unwrap()
    }

    /// Espera hasta `limit` a que se cumpla `cond`.
    #[cfg(unix)]
    fn wait_until(limit: Duration, mut cond: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + limit;
        while Instant::now() < deadline {
            if cond() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        cond()
    }

    // S4 (R4-001): basura en el stdout del host es un error fatal del flujo:
    // el cliente queda muerto aunque el proceso siga vivo, `last_error` da el
    // motivo y `request` devuelve su id sin enviar nada.
    #[cfg(unix)]
    #[test]
    fn exthost_garbage_on_stdout_marks_the_client_dead() {
        // Declara un frame de 4 GiB y luego cuenta los bytes que recibe por
        // stdin hasta el EOF; el conteo sale por stderr.
        let mut client = fake_host(r"printf '\377\377\377\377junk'; exec wc -c >&2");
        assert!(
            wait_until(Duration::from_secs(2), || !client.is_running()),
            "the client should be dead after garbage"
        );
        assert!(matches!(client.child.try_wait(), Ok(None)), "the process is still alive");
        let reason = client.last_error().expect("a dead client says why");
        assert!(reason.contains("exceeds"), "{reason}");
        assert_eq!(client.request(Body::Ping { nonce: 7 }), 1);
        // Al apagar se cierra el stdin sin enviar nada: `wc` cuenta 0 bytes.
        assert!(matches!(client.shutdown().unwrap(), ShutdownStatus::Exited(_)));
        assert!(
            wait_until(Duration::from_secs(2), || !client.stderr_tail().is_empty()),
            "wc should report through stderr"
        );
        assert_eq!(client.stderr_tail()[0].trim(), "0");
    }

    // S4 (R4-001): el EOF del stdout del host también deja al cliente muerto.
    #[cfg(unix)]
    #[test]
    fn exthost_stdout_eof_marks_the_client_dead() {
        let mut client = fake_host("exec >&-; exec cat >/dev/null");
        assert!(
            wait_until(Duration::from_secs(2), || !client.is_running()),
            "the client should be dead after EOF"
        );
        assert!(matches!(client.child.try_wait(), Ok(None)), "the process is still alive");
        let reason = client.last_error().expect("a dead client says why");
        assert!(reason.contains("EOF"), "{reason}");
        assert!(matches!(client.shutdown().unwrap(), ShutdownStatus::Exited(_)));
    }

    // S4 (R4-002): el stderr del host se guarda en un anillo de las últimas
    // 200 líneas.
    #[cfg(unix)]
    #[test]
    fn exthost_stderr_tail_keeps_the_last_200_lines() {
        let client = fake_host(
            "i=0; while [ $i -lt 250 ]; do echo \"line $i\" >&2; i=$((i+1)); done; \
             exec cat >/dev/null",
        );
        assert!(
            wait_until(Duration::from_secs(5), || {
                client.stderr_tail().last().map(String::as_str) == Some("line 249")
            }),
            "stderr was not captured: {:?}",
            client.stderr_tail().last()
        );
        let tail = client.stderr_tail();
        assert_eq!(tail.len(), STDERR_TAIL_LINES);
        assert_eq!(tail[0], "line 50");
    }
}
