//! Runtime de JavaScript del host (ADR-001, decisiones 2, 5 y 6).
//!
//! Un único `rquickjs::Runtime` con un único `Context`, límite de memoria y un
//! manejador de interrupciones que hace de watchdog: cada request del editor
//! es una macrotarea con un plazo (2 s por defecto) que incluye el vaciado de
//! la cola de microtareas. Si el plazo vence, QuickJS lanza una excepción no
//! capturable, la macrotarea termina con `TIMEOUT` y el runtime sigue usable.
//!
//! Los módulos CommonJS se compilan a bytecode de QuickJS y se guardan en
//! `<cache_dir>/<sha256 del código>.qjsc`; las cargas siguientes leen el
//! bytecode en vez de parsear. La resolución de rutas está en
//! [`crate::resolve`] y la lógica de `require` (caché por ruta, ciclos,
//! built-ins) en `prelude.js`.

use crate::resolve::{self, ModuleKind};
use crate::sha256::sha256_hex;
use crate::HostConfig;
use karkinos_exthost_protocol::{error_code, log_level, Body, Message};
use rquickjs::function::This;
use rquickjs::promise::PromiseState;
use rquickjs::{qjs, Array, Context, Ctx, Exception, Function, Object, Persistent, Runtime, Value};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

const PRELUDE: &str = include_str!("prelude.js");

/// Cabecera del envoltorio CommonJS. Va en la misma línea que la primera
/// línea del módulo para no desplazar los números de línea.
const WRAPPER_HEAD: &[u8] = b"(function (exports, require, module, __filename, __dirname) {";
const WRAPPER_TAIL: &[u8] = b"\n})";
/// Cambia si cambia el envoltorio: invalida el bytecode cacheado.
const WRAPPER_VERSION: u32 = 1;

/// Formato de un `.qjsc`: `CACHE_MAGIC`, `u32` LE con la longitud de la
/// etiqueta del motor, la etiqueta, `u64` LE con la longitud del bytecode,
/// `u64` LE con su suma de verificación ([`checksum`]) y el bytecode.
const CACHE_MAGIC: &[u8; 8] = b"KKQJSBC\x02";

/// Tope de un mensaje de error o de `console` (64 KiB). Un frame nunca puede
/// superar el máximo del protocolo por culpa de una extensión.
const MAX_MESSAGE_LEN: usize = 64 * 1024;
/// Tope de salida de `console` acumulada en una macrotarea (4 MiB): una
/// extensión que imprime en bucle no agota la memoria del host.
const MAX_PENDING_LOG_BYTES: usize = 4 * 1024 * 1024;

/// Tope de lectura para módulos y JSON (64 MiB): evita agotar la memoria del
/// host con un archivo gigante antes de que actúe el límite de QuickJS.
const MAX_SOURCE_LEN: u64 = 64 * 1024 * 1024;

/// Contadores del runtime, para pruebas y diagnóstico.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RuntimeStats {
    /// Módulos JavaScript parseados desde el código fuente.
    pub modules_compiled: u64,
    /// Módulos cargados desde bytecode cacheado (sin parsear).
    pub bytecode_cache_hits: u64,
}

/// Error de una macrotarea, ya listo para `Body::Error`.
#[derive(Debug)]
pub(crate) struct EngineError {
    code: u32,
    message: String,
}

impl EngineError {
    fn new(code: u32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub(crate) fn into_body(self) -> Body {
        Body::Error {
            code: self.code,
            message: self.message,
        }
    }
}

pub(crate) fn unknown_extension(id: &str) -> EngineError {
    EngineError::new(
        error_code::UNKNOWN_EXTENSION,
        format!("extension '{id}' is not loaded"),
    )
}

/// Directorio de una extensión cargada. Las funciones nativas reciben su
/// índice, nunca una raíz elegida por JavaScript.
struct Root {
    dir: PathBuf,
    cache_dir: Option<PathBuf>,
}

/// Estado compartido con las funciones nativas y el manejador de
/// interrupciones (todo en el hilo de JavaScript).
struct Shared {
    roots: RefCell<Vec<Root>>,
    logs: RefCell<Vec<Message>>,
    /// Bytes de `logs`; al superar el tope se descarta el resto.
    log_bytes: Cell<usize>,
    deadline: Cell<Option<Instant>>,
    timed_out: Cell<bool>,
    stats: Cell<RuntimeStats>,
    /// Identifica motor, envoltorio y arquitectura en los `.qjsc`.
    engine_tag: Vec<u8>,
}

impl Shared {
    fn root(&self, index: u32) -> Option<(PathBuf, Option<PathBuf>)> {
        self.roots
            .borrow()
            .get(index as usize)
            .map(|r| (r.dir.clone(), r.cache_dir.clone()))
    }

    fn bump(&self, f: impl FnOnce(&mut RuntimeStats)) {
        let mut stats = self.stats.get();
        f(&mut stats);
        self.stats.set(stats);
    }

    fn log(&self, level: u8, message: String) {
        let used = self.log_bytes.get();
        if used >= MAX_PENDING_LOG_BYTES {
            return;
        }
        let mut message = truncate_message(message);
        let used = used + message.len();
        if used >= MAX_PENDING_LOG_BYTES {
            message = "console output truncated: too much output in one task".to_owned();
        }
        self.log_bytes.set(used);
        self.logs.borrow_mut().push(Message::Notification {
            body: Body::Log { level, message },
        });
    }
}

struct Extension {
    root: u32,
    exports: Persistent<Value<'static>>,
    /// `context` pasado a `activate` (sus `subscriptions` servirán para
    /// `deactivate` en una fase posterior).
    context: Option<Persistent<Object<'static>>>,
}

/// Runtime de QuickJS con las extensiones cargadas.
///
/// El orden de los campos importa: los `Persistent` se liberan antes que el
/// contexto y el runtime.
pub(crate) struct Engine {
    extensions: HashMap<String, Extension>,
    require_from: Persistent<Function<'static>>,
    /// Quita de la caché de módulos los que no terminaron de evaluarse.
    purge_incomplete: Persistent<Function<'static>>,
    context: Context,
    runtime: Runtime,
    shared: Rc<Shared>,
    timeout: Duration,
}

impl Engine {
    pub(crate) fn new(config: HostConfig) -> Result<Self, EngineError> {
        let fail = |e: rquickjs::Error| {
            EngineError::new(
                error_code::LOAD_FAILED,
                format!("cannot start the JavaScript runtime: {e}"),
            )
        };
        let runtime = Runtime::new().map_err(fail)?;
        runtime.set_memory_limit(config.memory_limit);

        let shared = Rc::new(Shared {
            roots: RefCell::new(Vec::new()),
            logs: RefCell::new(Vec::new()),
            log_bytes: Cell::new(0),
            deadline: Cell::new(None),
            timed_out: Cell::new(false),
            stats: Cell::new(RuntimeStats::default()),
            engine_tag: engine_tag(),
        });

        // Watchdog: QuickJS llama a este manejador periódicamente mientras
        // ejecuta bytecode; devolver `true` interrumpe la ejecución con una
        // excepción que JavaScript no puede capturar.
        let watchdog = Rc::clone(&shared);
        runtime.set_interrupt_handler(Some(Box::new(move || match watchdog.deadline.get() {
            Some(deadline) if Instant::now() >= deadline => {
                watchdog.timed_out.set(true);
                true
            }
            _ => false,
        })));

        let context = Context::full(&runtime).map_err(fail)?;
        let (require_from, purge_incomplete) = context
            .with(|ctx| -> rquickjs::Result<_> {
                let native = native_object(&ctx, &shared)?;
                let prelude: Function = ctx.eval(PRELUDE)?;
                let api: Object = prelude.call((native,))?;
                let require_from: Function = api.get("requireFrom")?;
                let purge: Function = api.get("purgeIncomplete")?;
                Ok((
                    Persistent::save(&ctx, require_from),
                    Persistent::save(&ctx, purge),
                ))
            })
            .map_err(fail)?;

        Ok(Self {
            extensions: HashMap::new(),
            require_from,
            purge_incomplete,
            context,
            runtime,
            shared,
            timeout: config.macrotask_timeout,
        })
    }

    pub(crate) fn stats(&self) -> RuntimeStats {
        self.shared.stats.get()
    }

    /// Mueve a `out` las notificaciones `Log` pendientes.
    pub(crate) fn drain_logs(&mut self, out: &mut Vec<Message>) {
        out.append(&mut self.shared.logs.borrow_mut());
        self.shared.log_bytes.set(0);
    }

    /// Evalúa el módulo principal de una extensión y guarda sus exports.
    pub(crate) fn load_extension(
        &mut self,
        id: &str,
        dir: &str,
        main: &str,
        cache_dir: &str,
    ) -> Result<(), EngineError> {
        let root_dir = Path::new(dir)
            .canonicalize()
            .ok()
            .filter(|p| p.is_dir())
            .ok_or_else(|| {
                EngineError::new(
                    error_code::LOAD_FAILED,
                    format!("extension directory '{dir}' does not exist"),
                )
            })?;
        let cache_dir = (!cache_dir.is_empty()).then(|| PathBuf::from(cache_dir));
        let root = self.root_index(root_dir.clone(), cache_dir);

        let request = main_request(main);
        let root_str = root_dir.to_string_lossy().into_owned();
        let require_from = self.require_from.clone();
        let result = self.macrotask(move |ctx| {
            let require_from = require_from.restore(ctx)?;
            let exports: Value = require_from.call((root, root_str, request))?;
            drain_microtasks(ctx)?;
            Ok(Persistent::save(ctx, exports))
        });
        let exports = result.map_err(|f| self.failure(f, error_code::LOAD_FAILED))?;
        self.extensions.insert(
            id.to_owned(),
            Extension {
                root,
                exports,
                context: None,
            },
        );
        Ok(())
    }

    /// Llama a `activate(context)` y espera su promesa, si la devuelve.
    /// Devuelve la duración en milisegundos.
    pub(crate) fn activate(&mut self, id: &str) -> Result<u32, EngineError> {
        let ext = self
            .extensions
            .get(id)
            .ok_or_else(|| unknown_extension(id))?;
        let exports = ext.exports.clone();
        let (root_dir, _) = self
            .shared
            .root(ext.root)
            .ok_or_else(|| unknown_extension(id))?;
        let extension_path = root_dir.to_string_lossy().into_owned();

        let start = Instant::now();
        let result = self.macrotask(move |ctx| {
            let exports = exports.restore(ctx)?;
            let context = Object::new(ctx.clone())?;
            context.set("subscriptions", Array::new(ctx.clone())?)?;
            context.set("extensionPath", extension_path)?;
            let activate = match exports.as_object() {
                Some(object) => object.get::<_, Value>("activate")?.into_function(),
                None => None,
            };
            if let Some(activate) = activate {
                let returned: Value = activate.call((This(exports.clone()), context.clone()))?;
                match returned.into_promise() {
                    Some(promise) => await_promise(ctx, &promise)?,
                    None => drain_microtasks(ctx)?,
                }
            }
            Ok(Persistent::save(ctx, context))
        });
        let millis = u32::try_from(start.elapsed().as_millis()).unwrap_or(u32::MAX);
        let context = result.map_err(|f| self.failure(f, error_code::ACTIVATION_FAILED))?;
        if let Some(ext) = self.extensions.get_mut(id) {
            ext.context = Some(context);
        }
        Ok(millis)
    }

    fn root_index(&self, dir: PathBuf, cache_dir: Option<PathBuf>) -> u32 {
        let mut roots = self.shared.roots.borrow_mut();
        let index = match roots.iter().position(|r| r.dir == dir) {
            Some(i) => {
                roots[i].cache_dir = cache_dir;
                i
            }
            None => {
                roots.push(Root { dir, cache_dir });
                roots.len() - 1
            }
        };
        u32::try_from(index).expect("fewer than 2^32 extensions")
    }

    /// Ejecuta `f` como una macrotarea con el plazo del watchdog.
    fn macrotask<T>(
        &self,
        f: impl for<'js> FnOnce(&Ctx<'js>) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        self.shared.timed_out.set(false);
        self.shared
            .deadline
            .set(Some(Instant::now() + self.timeout));
        let result = self.context.with(|ctx| {
            f(&ctx).map_err(|failure| match failure {
                // La excepción pendiente se convierte en texto dentro del
                // contexto, antes de soltarlo.
                Failure::Js(rquickjs::Error::Exception) => {
                    Failure::Message(describe_exception(&ctx.catch()))
                }
                other => other,
            })
        });
        self.shared.deadline.set(None);
        if result.is_err() {
            // Una interrupción del watchdog no la puede capturar el `catch`
            // del preludio: los módulos a medio evaluar se quitan aquí para
            // que una carga posterior los vuelva a evaluar.
            let purge = self.purge_incomplete.clone();
            self.context.with(|ctx| {
                if let Err(e) = purge.restore(&ctx).and_then(|f| f.call::<_, ()>(())) {
                    let detail = describe_exception(&ctx.catch());
                    eprintln!("karkinos-exthost: cannot purge the module cache: {e}: {detail}");
                }
            });
            // Libera lo que haya dejado una extensión que agotó la memoria.
            self.runtime.run_gc();
        }
        result
    }

    fn failure(&self, failure: Failure, code: u32) -> EngineError {
        if self.shared.timed_out.replace(false) {
            return EngineError::new(
                error_code::TIMEOUT,
                format!(
                    "extension code ran for more than {} and was stopped by the watchdog",
                    describe_duration(self.timeout)
                ),
            );
        }
        let message = match failure {
            Failure::Js(e) => e.to_string(),
            Failure::Message(m) => m,
        };
        EngineError::new(code, truncate_message(message))
    }
}

/// Recorta `message` a [`MAX_MESSAGE_LEN`] bytes sin partir un carácter.
fn truncate_message(mut message: String) -> String {
    if message.len() > MAX_MESSAGE_LEN {
        let mut end = MAX_MESSAGE_LEN;
        while !message.is_char_boundary(end) {
            end -= 1;
        }
        message.truncate(end);
        message.push_str("… (truncated)");
    }
    message
}

/// Error interno de una macrotarea.
enum Failure {
    Js(rquickjs::Error),
    Message(String),
}

impl From<rquickjs::Error> for Failure {
    fn from(e: rquickjs::Error) -> Self {
        Failure::Js(e)
    }
}

fn describe_duration(d: Duration) -> String {
    if d.subsec_millis() == 0 {
        format!("{} s", d.as_secs())
    } else {
        format!("{} ms", d.as_millis())
    }
}

/// `main` del manifiesto como petición relativa (`out/x.js` → `./out/x.js`).
fn main_request(main: &str) -> String {
    if main.is_empty() {
        "./".to_owned()
    } else if main.starts_with("./") || main.starts_with("../") || Path::new(main).is_absolute() {
        main.to_owned()
    } else {
        format!("./{main}")
    }
}

/// Texto de una excepción: `Nombre: mensaje` y la pila si la hay.
fn describe_exception(value: &Value<'_>) -> String {
    if let Some(exception) = value.as_exception() {
        let name = exception
            .get::<_, Option<String>>("name")
            .ok()
            .flatten()
            .unwrap_or_else(|| "Error".to_owned());
        let mut out = format!("{name}: {}", exception.message().unwrap_or_default());
        if let Some(stack) = exception.stack().filter(|s| !s.trim().is_empty()) {
            out.push('\n');
            out.push_str(stack.trim_end());
        }
        return out;
    }
    if let Some(s) = value.as_string().and_then(|s| s.to_string().ok()) {
        return s;
    }
    format!("uncaught exception: {value:?}")
}

/// Vacía la cola de microtareas. Una tarea que lanza se informa como
/// `console.error` y no detiene las demás; la interrupción del watchdog sí.
fn drain_microtasks(ctx: &Ctx<'_>) -> Result<(), Failure> {
    loop {
        match ctx.drain_jobs() {
            Ok(()) => return Ok(()),
            Err(job_error) => {
                let value = job_error.into_value(ctx)?;
                if is_uncatchable(&value) {
                    return Err(Failure::Message(describe_exception(&value)));
                }
                if let Some(shared) = ctx.userdata::<SharedRef>() {
                    shared.0.log(
                        log_level::ERROR,
                        format!(
                            "uncaught exception in a microtask: {}",
                            describe_exception(&value)
                        ),
                    );
                }
            }
        }
    }
}

/// Espera una promesa vaciando microtareas, dentro del plazo de la macrotarea.
fn await_promise(ctx: &Ctx<'_>, promise: &rquickjs::Promise<'_>) -> Result<(), Failure> {
    loop {
        match promise.state() {
            PromiseState::Resolved => return drain_microtasks(ctx),
            PromiseState::Rejected => {
                // `result` lanza el motivo del rechazo como excepción pendiente.
                let _ = promise.result::<Value>();
                return Err(Failure::Js(rquickjs::Error::Exception));
            }
            PromiseState::Pending => {
                // SAFETY: `ctx` es válido dentro de `Context::with`.
                let pending =
                    unsafe { qjs::JS_IsJobPending(qjs::JS_GetRuntime(ctx.as_raw().as_ptr())) };
                if !pending {
                    return Err(Failure::Message(
                        "activate() returned a promise that never settles (timers and I/O are not available yet)"
                            .to_owned(),
                    ));
                }
                drain_microtasks(ctx)?;
            }
        }
    }
}

fn is_uncatchable(value: &Value<'_>) -> bool {
    // SAFETY: solo inspecciona la etiqueta y la marca del objeto.
    unsafe { qjs::JS_IsUncatchableError(value.as_raw()) }
}

/// `Rc<Shared>` guardado como userdata del contexto, para las funciones que
/// solo reciben `Ctx`.
struct SharedRef(Rc<Shared>);

// SAFETY: `SharedRef` no contiene valores de JavaScript.
unsafe impl<'js> rquickjs::JsLifetime<'js> for SharedRef {
    type Changed<'to> = SharedRef;
}

fn engine_tag() -> Vec<u8> {
    // SAFETY: `JS_GetVersion` devuelve una cadena estática terminada en NUL.
    let version = unsafe { std::ffi::CStr::from_ptr(qjs::JS_GetVersion()) }
        .to_string_lossy()
        .into_owned();
    format!(
        "quickjs-ng {version}; wrapper {WRAPPER_VERSION}; {} {}-bit {}",
        std::env::consts::ARCH,
        usize::BITS,
        if cfg!(target_endian = "little") {
            "le"
        } else {
            "be"
        }
    )
    .into_bytes()
}

// ---------------------------------------------------------------------------
// Funciones nativas para el preludio
// ---------------------------------------------------------------------------

fn throw(ctx: &Ctx<'_>, message: &str) -> rquickjs::Error {
    Exception::throw_message(ctx, message)
}

fn native_object<'js>(ctx: &Ctx<'js>, shared: &Rc<Shared>) -> rquickjs::Result<Object<'js>> {
    if ctx.store_userdata(SharedRef(Rc::clone(shared))).is_err() {
        return Err(rquickjs::Error::Unknown);
    }
    let native = Object::new(ctx.clone())?;

    let s = Rc::clone(shared);
    native.set(
        "resolve",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>, root: u32, from: String, request: String| {
                native_resolve(&ctx, &s, root, &from, &request)
            },
        )?,
    )?;

    let s = Rc::clone(shared);
    native.set(
        "compile",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>, root: u32, filename: String| {
                let (path, cache_dir) = checked_path(&ctx, &s, root, &filename)?;
                let source =
                    read_limited(&path).map_err(|e| throw(&ctx, &format!("{filename}: {e}")))?;
                compile_module(&ctx, &s, cache_dir.as_deref(), &path, source)
            },
        )?,
    )?;

    let s = Rc::clone(shared);
    native.set(
        "readJson",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>, root: u32, filename: String| -> rquickjs::Result<Value<'js>> {
                let (path, _) = checked_path(&ctx, &s, root, &filename)?;
                let text =
                    read_limited(&path).map_err(|e| throw(&ctx, &format!("{filename}: {e}")))?;
                ctx.json_parse(strip_bom(text))
            },
        )?,
    )?;

    let s = Rc::clone(shared);
    native.set(
        "log",
        Function::new(ctx.clone(), move |level: u8, message: String| {
            s.log(level, message)
        })?,
    )?;

    Ok(native)
}

fn native_resolve<'js>(
    ctx: &Ctx<'js>,
    shared: &Shared,
    root: u32,
    from: &str,
    request: &str,
) -> rquickjs::Result<Array<'js>> {
    let (root_dir, _) = shared
        .root(root)
        .ok_or_else(|| throw(ctx, "unknown extension root"))?;
    let from = PathBuf::from(from);
    if !resolve::is_inside(&root_dir, &from) {
        return Err(throw(
            ctx,
            "require() called from outside the extension directory",
        ));
    }
    let read_main = |package: &Path| read_package_main(ctx, package);
    let resolved = resolve::resolve(&root_dir, &from, request, &read_main)
        .map_err(|e| throw(ctx, &e.message(request)))?;
    let dirname = resolved
        .path
        .parent()
        .unwrap_or(&root_dir)
        .to_string_lossy()
        .into_owned();
    let out = Array::new(ctx.clone())?;
    out.set(0, resolved.path.to_string_lossy().into_owned())?;
    out.set(1, dirname)?;
    out.set(2, resolved.kind == ModuleKind::Json)?;
    Ok(out)
}

/// Vuelve a canonizar y confinar una ruta que llega desde JavaScript: el
/// preludio solo pasa rutas ya resueltas, pero Rust no se fía.
fn checked_path(
    ctx: &Ctx<'_>,
    shared: &Shared,
    root: u32,
    filename: &str,
) -> rquickjs::Result<(PathBuf, Option<PathBuf>)> {
    let (root_dir, cache_dir) = shared
        .root(root)
        .ok_or_else(|| throw(ctx, "unknown extension root"))?;
    let path = resolve::canonical_inside(&root_dir, Path::new(filename))
        .map_err(|e| throw(ctx, &e.message(filename)))?;
    Ok((path, cache_dir))
}

fn read_limited(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path)?;
    let mut out = Vec::new();
    file.take(MAX_SOURCE_LEN + 1).read_to_end(&mut out)?;
    if out.len() as u64 > MAX_SOURCE_LEN {
        return Err(std::io::Error::other("file is larger than 64 MiB"));
    }
    Ok(out)
}

fn strip_bom(mut bytes: Vec<u8>) -> Vec<u8> {
    if bytes.starts_with(b"\xEF\xBB\xBF") {
        bytes.drain(..3);
    }
    bytes
}

/// Campo `main` de un `package.json` (o `None` si no es un string).
fn read_package_main(ctx: &Ctx<'_>, package: &Path) -> Option<String> {
    let text = read_limited(package).ok()?;
    let value = match ctx.json_parse(strip_bom(text)) {
        Ok(value) => value,
        Err(_) => {
            // JSON inválido: Node lo ignora a efectos de `main`.
            let _ = ctx.catch();
            return None;
        }
    };
    value
        .as_object()?
        .get::<_, Option<String>>("main")
        .ok()
        .flatten()
}

// ---------------------------------------------------------------------------
// Compilación y caché de bytecode
// ---------------------------------------------------------------------------

fn is_exception(value: qjs::JSValue) -> bool {
    // SAFETY: solo lee la etiqueta del valor.
    unsafe { qjs::JS_VALUE_GET_TAG(value) == qjs::JS_TAG_EXCEPTION }
}

/// Devuelve la función envoltorio del módulo, desde la caché si es posible.
fn compile_module<'js>(
    ctx: &Ctx<'js>,
    shared: &Shared,
    cache_dir: Option<&Path>,
    path: &Path,
    source: Vec<u8>,
) -> rquickjs::Result<Value<'js>> {
    let cache_file = cache_dir.map(|dir| dir.join(format!("{}.qjsc", sha256_hex(&source))));
    if let Some(bytecode) = cache_file
        .as_deref()
        .and_then(|file| read_cache_file(file, &shared.engine_tag))
    {
        // SAFETY: el bytecode lo escribió este mismo motor (la etiqueta
        // coincide) y su suma de verificación se comprobó antes de leerlo.
        match unsafe { eval_bytecode(ctx, &bytecode) } {
            Ok(function) => {
                shared.bump(|s| s.bytecode_cache_hits += 1);
                return Ok(function);
            }
            // Entrada inservible: se descarta y se recompila.
            Err(_) => drop(ctx.catch()),
        }
    }

    let mut wrapped =
        Vec::with_capacity(WRAPPER_HEAD.len() + source.len() + WRAPPER_TAIL.len() + 1);
    wrapped.extend_from_slice(WRAPPER_HEAD);
    if let Some(rest) = source.strip_prefix(b"#!") {
        // Shebang: se comenta para que el envoltorio siga siendo válido.
        wrapped.extend_from_slice(b"//");
        wrapped.extend_from_slice(rest);
    } else {
        wrapped.extend_from_slice(&source);
    }
    wrapped.extend_from_slice(WRAPPER_TAIL);
    let filename = std::ffi::CString::new(path.to_string_lossy().into_owned())
        .map_err(|_| throw(ctx, "module path contains a NUL byte"))?;
    let len = wrapped.len();
    // QuickJS exige un NUL después de la entrada.
    wrapped.push(0);

    let raw = ctx.as_raw().as_ptr();
    // SAFETY: `wrapped` termina en NUL y vive durante la llamada; el valor
    // devuelto es nuestro y se consume en `JS_EvalFunction`.
    let compiled = unsafe {
        qjs::JS_Eval(
            raw,
            wrapped.as_ptr().cast(),
            len as _,
            filename.as_ptr(),
            (qjs::JS_EVAL_TYPE_GLOBAL | qjs::JS_EVAL_FLAG_COMPILE_ONLY) as i32,
        )
    };
    if is_exception(compiled) {
        return Err(rquickjs::Error::Exception);
    }
    shared.bump(|s| s.modules_compiled += 1);

    if let Some(file) = &cache_file {
        // SAFETY: `compiled` es bytecode de función válido; el búfer devuelto
        // se copia y se libera con `js_free`.
        let bytecode = unsafe {
            let mut size = 0;
            let buf = qjs::JS_WriteObject(
                raw,
                &mut size,
                compiled,
                // Sin el texto fuente de cada función: el bytecode pesa menos
                // y se lee antes. Se conservan los números de línea.
                (qjs::JS_WRITE_OBJ_BYTECODE | qjs::JS_WRITE_OBJ_STRIP_SOURCE) as i32,
            );
            if buf.is_null() {
                drop(ctx.catch());
                None
            } else {
                let copy = std::slice::from_raw_parts(buf, size as usize).to_vec();
                qjs::js_free(raw, buf.cast());
                Some(copy)
            }
        };
        if let Some(bytecode) = bytecode {
            if let Err(e) = write_cache_file(file, &shared.engine_tag, &bytecode) {
                eprintln!("karkinos-exthost: cannot write {}: {e}", file.display());
            }
        }
    }

    // SAFETY: `JS_EvalFunction` consume `compiled`.
    let function = unsafe { qjs::JS_EvalFunction(raw, compiled) };
    if is_exception(function) {
        return Err(rquickjs::Error::Exception);
    }
    // SAFETY: valor recién devuelto por QuickJS; pasa a ser nuestro.
    Ok(unsafe { Value::from_raw(ctx.clone(), function) })
}

/// Lee bytecode de función y lo evalúa para obtener el envoltorio.
///
/// # Safety
/// `bytecode` debe venir de `JS_WriteObject` de este mismo motor.
unsafe fn eval_bytecode<'js>(ctx: &Ctx<'js>, bytecode: &[u8]) -> rquickjs::Result<Value<'js>> {
    let raw = ctx.as_raw().as_ptr();
    let object = qjs::JS_ReadObject(
        raw,
        bytecode.as_ptr(),
        bytecode.len() as _,
        qjs::JS_READ_OBJ_BYTECODE as i32,
    );
    if is_exception(object) {
        return Err(rquickjs::Error::Exception);
    }
    if qjs::JS_VALUE_GET_TAG(object) != qjs::JS_TAG_FUNCTION_BYTECODE {
        qjs::JS_FreeValue(raw, object);
        return Err(rquickjs::Error::Unknown);
    }
    let function = qjs::JS_EvalFunction(raw, object);
    if is_exception(function) {
        return Err(rquickjs::Error::Exception);
    }
    let function = Value::from_raw(ctx.clone(), function);
    if function.is_function() {
        Ok(function)
    } else {
        Err(rquickjs::Error::Unknown)
    }
}

/// Devuelve el bytecode de `file` si la cabecera, la etiqueta del motor y el
/// SHA-256 coinciden. Cualquier otra cosa (ausente, truncado, corrupto, de
/// otra versión) es un fallo de caché.
fn read_cache_file(file: &Path, engine_tag: &[u8]) -> Option<Vec<u8>> {
    let data = std::fs::read(file).ok()?;
    let rest = data.strip_prefix(CACHE_MAGIC.as_slice())?;
    let (tag_len, rest) = rest.split_first_chunk::<4>()?;
    let tag_len = u32::from_le_bytes(*tag_len) as usize;
    let (tag, rest) = rest.split_at_checked(tag_len)?;
    if tag != engine_tag {
        return None;
    }
    let (len, rest) = rest.split_first_chunk::<8>()?;
    let (sum, bytecode) = rest.split_first_chunk::<8>()?;
    if bytecode.is_empty()
        || u64::from_le_bytes(*len) != bytecode.len() as u64
        || u64::from_le_bytes(*sum) != checksum(bytecode)
    {
        return None;
    }
    Some(bytecode.to_vec())
}

/// Suma de verificación rápida (varios GB/s) contra archivos truncados o
/// corruptos. No es criptográfica: quien puede escribir en el directorio de
/// caché ya puede escribir código. La clave del archivo sí es el SHA-256 del
/// código fuente.
fn checksum(data: &[u8]) -> u64 {
    const P1: u64 = 0x9E37_79B1_85EB_CA87;
    const P2: u64 = 0xC2B2_AE3D_27D4_EB4F;
    // Cuatro carriles independientes para aprovechar el paralelismo de la CPU.
    let mut lanes = [P1, P2, !P1, !P2];
    let (blocks, rest) = data.as_chunks::<32>();
    for block in blocks {
        for (lane, word) in lanes.iter_mut().zip(block.as_chunks::<8>().0) {
            *lane = (*lane ^ u64::from_le_bytes(*word))
                .wrapping_mul(P1)
                .rotate_left(31);
        }
    }
    let mut h = lanes.iter().fold(data.len() as u64, |h, &l| {
        (h ^ l).wrapping_mul(P2).rotate_left(27)
    });
    for &byte in rest {
        h = (h ^ u64::from(byte)).wrapping_mul(P1);
    }
    h ^= h >> 33;
    h = h.wrapping_mul(P2);
    h ^ (h >> 29)
}

/// Escribe el `.qjsc` en un temporal y lo renombra: un lector concurrente
/// nunca ve un archivo a medias.
fn write_cache_file(file: &Path, engine_tag: &[u8], bytecode: &[u8]) -> std::io::Result<()> {
    let dir = file.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let mut data =
        Vec::with_capacity(CACHE_MAGIC.len() + 4 + engine_tag.len() + 16 + bytecode.len());
    data.extend_from_slice(CACHE_MAGIC);
    data.extend_from_slice(&(engine_tag.len() as u32).to_le_bytes());
    data.extend_from_slice(engine_tag);
    data.extend_from_slice(&(bytecode.len() as u64).to_le_bytes());
    data.extend_from_slice(&checksum(bytecode).to_le_bytes());
    data.extend_from_slice(bytecode);
    let tmp = file.with_extension(format!("qjsc.{}.tmp", std::process::id()));
    std::fs::write(&tmp, &data)?;
    std::fs::rename(&tmp, file).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_request_is_relative() {
        assert_eq!(main_request("out/extension.js"), "./out/extension.js");
        assert_eq!(main_request("./out/extension"), "./out/extension");
        assert_eq!(main_request(""), "./");
    }

    #[test]
    fn cache_file_round_trip_and_rejections() {
        let dir =
            std::env::temp_dir().join(format!("kk-exthost-unit-cache-{}", std::process::id()));
        let file = dir.join("x.qjsc");
        write_cache_file(&file, b"tag", b"bytecode").unwrap();
        assert_eq!(
            read_cache_file(&file, b"tag").as_deref(),
            Some(&b"bytecode"[..])
        );
        assert_eq!(read_cache_file(&file, b"other"), None);
        let mut data = std::fs::read(&file).unwrap();
        *data.last_mut().unwrap() ^= 1;
        std::fs::write(&file, &data).unwrap();
        assert_eq!(read_cache_file(&file, b"tag"), None);
        std::fs::write(&file, &data[..10]).unwrap();
        assert_eq!(read_cache_file(&file, b"tag"), None);
        // Un byte cambiado en medio también se detecta.
        let mut data = std::fs::read(&file).unwrap_or_default();
        data.clear();
        write_cache_file(&file, b"tag", &[7u8; 1000]).unwrap();
        data.extend(std::fs::read(&file).unwrap());
        let mid = data.len() - 500;
        data[mid] ^= 0x10;
        std::fs::write(&file, &data).unwrap();
        assert_eq!(read_cache_file(&file, b"tag"), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
