//! Pruebas de aceptación de S5 (runtime de JavaScript) contra [`Host`]
//! directamente, sin proceso: cada prueba carga una extensión de
//! `tests/fixtures` y observa respuestas y notificaciones `Log`.

mod common;

use common::{cache_extension, fixture, TempDir};
use karkinos_exthost::{Host, HostConfig};
use karkinos_exthost_protocol::{error_code, log_level, Body, Message};
use std::path::Path;
use std::time::{Duration, Instant};

/// Respuesta a un request más los `Log` emitidos antes de ella.
struct Reply {
    body: Body,
    logs: Vec<(u8, String)>,
}

struct Harness {
    host: Host,
    next_id: u32,
}

impl Harness {
    fn new() -> Self {
        Self::with_config(HostConfig::default())
    }

    fn with_config(config: HostConfig) -> Self {
        Self {
            host: Host::with_config(1, config),
            next_id: 1,
        }
    }

    fn call(&mut self, body: Body) -> Reply {
        let id = self.next_id;
        self.next_id += 1;
        let mut out = Vec::new();
        self.host.handle(Message::Request { id, body }, &mut out);
        let mut logs = Vec::new();
        let mut reply = None;
        for msg in out {
            match msg {
                Message::Notification {
                    body: Body::Log { level, message },
                } => {
                    assert!(reply.is_none(), "Log after the response: {message}");
                    logs.push((level, message));
                }
                Message::Response { id: got, body } if got == id => {
                    assert!(reply.is_none(), "two responses to request {id}");
                    reply = Some(body);
                }
                other => panic!("unexpected message {other:?}"),
            }
        }
        Reply {
            body: reply.expect("every request gets one response"),
            logs,
        }
    }

    fn load(&mut self, id: &str, dir: &str, cache_dir: &str) -> Reply {
        self.call(Body::LoadExtension {
            id: id.into(),
            dir: dir.into(),
            main: "./extension.js".into(),
            cache_dir: cache_dir.into(),
        })
    }

    fn activate(&mut self, id: &str) -> Reply {
        self.call(Body::Activate { id: id.into() })
    }

    /// Carga y activa; exige que ambos pasos funcionen y devuelve los logs.
    fn load_and_activate(&mut self, id: &str, dir: &str) -> Vec<(u8, String)> {
        let loaded = self.load(id, dir, "");
        assert_eq!(loaded.body, Body::ExtensionLoaded { id: id.into() });
        let activated = self.activate(id);
        assert!(
            matches!(&activated.body, Body::Activated { id: got, .. } if got == id),
            "{:?}",
            activated.body
        );
        let mut logs = loaded.logs;
        logs.extend(activated.logs);
        logs
    }
}

fn messages(logs: &[(u8, String)]) -> Vec<&str> {
    logs.iter().map(|(_, m)| m.as_str()).collect()
}

fn expect_error(body: &Body, code: u32) -> &str {
    match body {
        Body::Error { code: got, message } if *got == code => message,
        other => panic!("expected Error {code}, got {other:?}"),
    }
}

// S5: grafo de `require` anidado (relativos, `../`, índice de directorio,
// `__filename`, `__dirname`, caché por ruta y `context` de `activate`).
#[test]
fn nested_require_graph_resolves_relative_paths() {
    let mut h = Harness::new();
    let logs = h.load_and_activate("t.nested", &fixture("nested"));
    assert_eq!(
        messages(&logs),
        ["hello NESTED from greet.js cached-true function true"]
    );
}

// S5: un paquete de `node_modules` se encuentra subiendo directorios dentro de
// la extensión, con `main` de `package.json` y con `index.js`.
#[test]
fn node_modules_package_is_found_upward() {
    let mut h = Harness::new();
    let logs = h.load_and_activate("t.nm", &fixture("node-modules"));
    assert_eq!(messages(&logs), ["007 8"]);
}

// S5: `require` de JSON, con y sin extensión, cacheado por ruta.
#[test]
fn json_require_parses_and_caches() {
    let mut h = Harness::new();
    let logs = h.load_and_activate("t.json", &fixture("json"));
    assert_eq!(messages(&logs), ["json-fixture 4 true"]);
}

// S5: un ciclo recibe los exports parciales, como en Node.
#[test]
fn cycle_gets_partial_exports() {
    let mut h = Harness::new();
    let logs = h.load_and_activate("t.cycle", &fixture("cycle"));
    assert_eq!(
        messages(&logs),
        [r#"a sees b; b saw {"name":"a","done":false}"#]
    );
}

// S5: `require('../../outside')` nunca sale del directorio de la extensión,
// aunque el archivo exista.
#[test]
fn escape_attempt_returns_error() {
    assert!(Path::new(&fixture("outside.js")).is_file());
    let mut h = Harness::new();
    let reply = h.load("t.escape", &fixture("escape/ext"), "");
    let message = expect_error(&reply.body, error_code::LOAD_FAILED);
    assert!(
        message.contains("outside the extension directory"),
        "{message}"
    );
    assert!(!message.contains("secret"), "{message}");
    // La extensión no quedó cargada.
    expect_error(&h.activate("t.escape").body, error_code::UNKNOWN_EXTENSION);
}

// S5: un enlace simbólico dentro de la extensión que apunta fuera también se
// rechaza (se comparan rutas canónicas).
#[cfg(unix)]
#[test]
fn symlink_escape_returns_error() {
    let tmp = TempDir::new("symlink");
    let ext = tmp.path().join("ext");
    std::fs::create_dir_all(&ext).unwrap();
    std::fs::write(tmp.path().join("secret.js"), "module.exports = 'secret';").unwrap();
    // Un hermano cuyo nombre empieza igual que `ext` no cuenta como dentro.
    std::fs::create_dir_all(tmp.path().join("ext-evil")).unwrap();
    std::fs::write(tmp.path().join("ext-evil/x.js"), "module.exports = 1;").unwrap();
    std::os::unix::fs::symlink(tmp.path().join("secret.js"), ext.join("link.js")).unwrap();
    std::fs::write(
        ext.join("extension.js"),
        "let r = []; for (const p of ['./link', '../ext-evil/x', '/etc/hostname']) {\
           try { require(p); r.push('loaded ' + p); } catch (e) { r.push(e.message); } }\
         console.log(r.join('|'));",
    )
    .unwrap();
    let mut h = Harness::new();
    let reply = h.load("t.link", &ext.to_string_lossy(), "");
    assert_eq!(
        reply.body,
        Body::ExtensionLoaded {
            id: "t.link".into()
        }
    );
    let line = &reply.logs[0].1;
    assert_eq!(
        line.matches("outside the extension directory").count(),
        3,
        "{line}"
    );
}

// S5: un bucle infinito en `activate` lo detiene el watchdog (2 s) con
// `TIMEOUT`; después el host sigue respondiendo y el runtime sigue usable.
#[test]
fn infinite_loop_is_stopped_by_watchdog_and_host_keeps_answering() {
    let mut h = Harness::new();
    assert_eq!(
        h.load("t.loop", &fixture("loop"), "").body,
        Body::ExtensionLoaded {
            id: "t.loop".into()
        }
    );
    let start = Instant::now();
    let reply = h.activate("t.loop");
    let elapsed = start.elapsed();
    let message = expect_error(&reply.body, error_code::TIMEOUT);
    assert!(message.contains("2"), "{message}");
    assert!(
        elapsed >= Duration::from_millis(1900) && elapsed < Duration::from_secs(5),
        "{elapsed:?}"
    );
    assert_eq!(
        h.call(Body::Ping { nonce: 9 }).body,
        Body::Pong { nonce: 9 }
    );
    // El mismo runtime ejecuta otra extensión sin problemas.
    let logs = h.load_and_activate("t.json", &fixture("json"));
    assert_eq!(messages(&logs), ["json-fixture 4 true"]);
}

// S5: `console.log/info/warn/error` llegan como `Log` con su nivel, antes de la
// respuesta, y una promesa de `activate` se espera vaciando las microtareas.
#[test]
fn console_output_arrives_as_log_notifications() {
    let mut h = Harness::new();
    let loaded = h.load("t.console", &fixture("console"), "");
    assert_eq!(
        loaded.body,
        Body::ExtensionLoaded {
            id: "t.console".into()
        }
    );
    assert_eq!(
        loaded.logs,
        vec![
            (log_level::LOG, "hello 42 { a: 1 } [ 1, 'x' ]".to_string()),
            (log_level::INFO, "info line".to_string()),
            (log_level::WARN, "warn line".to_string()),
            (log_level::ERROR, "boom".to_string()),
        ]
    );
    let activated = h.activate("t.console");
    assert!(
        matches!(activated.body, Body::Activated { .. }),
        "{:?}",
        activated.body
    );
    assert_eq!(
        activated.logs,
        vec![(log_level::LOG, "activated ok 7".to_string())]
    );
}

// S5: built-ins `path`, `events`, `util` y el stub de `vscode`.
#[test]
fn builtins_path_events_util_and_vscode_stub() {
    let mut h = Harness::new();
    let logs = h.load_and_activate("t.builtins", &fixture("builtins"));
    assert_eq!(
        messages(&logs),
        [
            "/a/c/d.js .gz /a/b",
            "1,once1,2 1",
            r#"n=5 {"k":1} hi 6"#,
            "vscode.window is not supported yet by the Karkinos extension host",
        ]
    );
}

// S5: un built-in que todavía no existe lanza "module not supported yet".
#[test]
fn unsupported_builtin_throws_clear_error() {
    let mut h = Harness::new();
    let reply = h.load("t.fs", &fixture("unsupported"), "");
    let message = expect_error(&reply.body, error_code::LOAD_FAILED);
    assert!(
        message.contains("module not supported yet: fs"),
        "{message}"
    );
}

// S5: un módulo inexistente da un error claro.
#[test]
fn missing_module_is_reported() {
    let tmp = TempDir::new("missing");
    std::fs::write(tmp.path().join("extension.js"), "require('./nope');").unwrap();
    let mut h = Harness::new();
    let reply = h.load("t.missing", &tmp.str(), "");
    let message = expect_error(&reply.body, error_code::LOAD_FAILED);
    assert!(message.contains("Cannot find module './nope'"), "{message}");
}

// S5: `Activate` de una extensión no cargada → Error.
#[test]
fn activate_unknown_extension_returns_error() {
    let mut h = Harness::new();
    expect_error(
        &h.activate("nobody.here").body,
        error_code::UNKNOWN_EXTENSION,
    );
}

// S5: el límite de memoria detiene a una extensión glotona y el host sigue vivo.
#[test]
fn memory_limit_is_enforced_and_host_survives() {
    let mut h = Harness::with_config(HostConfig {
        memory_limit: 64 * 1024 * 1024,
        ..HostConfig::default()
    });
    assert_eq!(
        h.load("t.mem", &fixture("memory"), "").body,
        Body::ExtensionLoaded { id: "t.mem".into() }
    );
    let reply = h.activate("t.mem");
    let message = expect_error(&reply.body, error_code::ACTIVATION_FAILED);
    assert!(message.contains("out of memory"), "{message}");
    assert_eq!(
        h.call(Body::Ping { nonce: 1 }).body,
        Body::Pong { nonce: 1 }
    );
    let logs = h.load_and_activate("t.cycle", &fixture("cycle"));
    assert_eq!(logs.len(), 1);
}

fn timed_load(ext: &str, cache_dir: &str) -> (Duration, Host) {
    let mut h = Harness::new();
    let start = Instant::now();
    let reply = h.load("t.cache", ext, cache_dir);
    let elapsed = start.elapsed();
    assert_eq!(
        reply.body,
        Body::ExtensionLoaded {
            id: "t.cache".into()
        }
    );
    (elapsed, h.host)
}

// S5: la segunda carga del mismo código (otro runtime, caché caliente) lee el
// bytecode `<sha256>.qjsc` en vez de parsear y es más rápida.
#[test]
fn second_load_of_same_source_is_faster_with_cache() {
    let tmp = TempDir::new("cache");
    let ext = cache_extension(&tmp);
    let cache = TempDir::new("cache-dir");

    let (cold, host) = timed_load(&ext, &cache.str());
    assert_eq!(host.runtime_stats().bytecode_cache_hits, 0);
    assert_eq!(host.runtime_stats().modules_compiled, 2);
    let source = std::fs::read(Path::new(&ext).join("generated.js")).unwrap();
    let key = karkinos_exthost::sha256_hex(&source);
    assert!(
        cache.path().join(format!("{key}.qjsc")).is_file(),
        "missing {key}.qjsc"
    );

    let mut uncached = Vec::new();
    let mut cached = Vec::new();
    for _ in 0..5 {
        uncached.push(timed_load(&ext, "").0);
        let (t, host) = timed_load(&ext, &cache.str());
        assert_eq!(host.runtime_stats().bytecode_cache_hits, 2);
        assert_eq!(host.runtime_stats().modules_compiled, 0);
        cached.push(t);
    }
    uncached.sort();
    cached.sort();
    println!(
        "load of a {} KiB extension: no cache min {:?} / median {:?}; cold cache {:?}; warm cache min {:?} / median {:?}",
        source.len() / 1024,
        uncached[0],
        uncached[2],
        cold,
        cached[0],
        cached[2]
    );
    assert!(
        cached[2] < uncached[2],
        "cache {cached:?} vs none {uncached:?}"
    );
}

// S5: un `.qjsc` corrupto o truncado no se ejecuta: se recompila y se reescribe.
#[test]
fn corrupt_bytecode_file_is_ignored_and_rewritten() {
    let tmp = TempDir::new("corrupt");
    std::fs::write(
        tmp.path().join("extension.js"),
        "exports.activate = () => console.log('fresh');",
    )
    .unwrap();
    let cache = TempDir::new("corrupt-cache");
    let ext = tmp.str();
    timed_load(&ext, &cache.str());
    let entry = std::fs::read_dir(cache.path())
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|x| x == "qjsc"))
        .expect("a .qjsc entry");
    let original = std::fs::read(&entry).unwrap();
    for corrupt in [
        original[..original.len() / 2].to_vec(),
        original.iter().map(|b| b ^ 0x5A).collect::<Vec<u8>>(),
        Vec::new(),
    ] {
        std::fs::write(&entry, &corrupt).unwrap();
        let mut h = Harness::new();
        assert_eq!(
            h.load("t.c", &ext, &cache.str()).body,
            Body::ExtensionLoaded { id: "t.c".into() }
        );
        assert_eq!(h.host.runtime_stats().bytecode_cache_hits, 0);
        assert_eq!(messages(&h.activate("t.c").logs), ["fresh"]);
        assert_eq!(std::fs::read(&entry).unwrap(), original);
    }
}

// S5 (watchdog): una carga interrumpida no deja módulos a medio evaluar en la
// caché; la siguiente carga los vuelve a evaluar.
#[test]
fn timeout_during_load_leaves_no_partial_modules() {
    let tmp = TempDir::new("partial");
    std::fs::write(
        tmp.path().join("extension.js"),
        "console.log('done=' + require('./slow').done);",
    )
    .unwrap();
    std::fs::write(
        tmp.path().join("slow.js"),
        "for (;;) {}\nexports.done = true;",
    )
    .unwrap();
    let mut h = Harness::with_config(HostConfig {
        macrotask_timeout: Duration::from_millis(200),
        ..HostConfig::default()
    });
    let reply = h.load("t.partial", &tmp.str(), "");
    let message = expect_error(&reply.body, error_code::TIMEOUT);
    assert!(message.contains("200 ms"), "{message}");
    std::fs::write(tmp.path().join("slow.js"), "exports.done = true;").unwrap();
    let reply = h.load("t.partial", &tmp.str(), "");
    assert_eq!(
        reply.body,
        Body::ExtensionLoaded {
            id: "t.partial".into()
        }
    );
    assert_eq!(messages(&reply.logs), ["done=true"]);
}

// S5 (robustez): la salida de `console` y los mensajes de error se acotan, así
// que ninguna extensión puede producir un frame demasiado grande.
#[test]
fn huge_console_output_and_error_messages_are_bounded() {
    let tmp = TempDir::new("flood");
    std::fs::write(
        tmp.path().join("extension.js"),
        "console.log('x'.repeat(10 * 1024 * 1024));\n\
         for (let i = 0; i < 50000; i++) console.log('line ' + i + ' ' + 'y'.repeat(100));\n\
         exports.activate = () => { throw new Error('z'.repeat(10 * 1024 * 1024)); };",
    )
    .unwrap();
    // Generar ~20 MB de salida tarda casi 2 s en debug y con la suite en
    // paralelo supera el vigilante por defecto; este test mide los topes de
    // salida, no el vigilante, así que le da un margen propio.
    let mut h = Harness::with_config(HostConfig {
        macrotask_timeout: std::time::Duration::from_secs(30),
        ..HostConfig::default()
    });
    let loaded = h.load("t.flood", &tmp.str(), "");
    assert_eq!(
        loaded.body,
        Body::ExtensionLoaded {
            id: "t.flood".into()
        }
    );
    assert!(
        loaded.logs[0].1.len() <= 64 * 1024 + 32,
        "{}",
        loaded.logs[0].1.len()
    );
    let total: usize = loaded.logs.iter().map(|(_, m)| m.len()).sum();
    assert!(total <= 4 * 1024 * 1024 + 64 * 1024, "{total}");
    assert!(loaded.logs.last().unwrap().1.contains("truncated"));
    let message =
        expect_error(&h.activate("t.flood").body, error_code::ACTIVATION_FAILED).to_owned();
    assert!(message.len() <= 64 * 1024 + 32, "{}", message.len());
    // La cuota de logs se reinicia en cada macrotarea.
    let logs = h.load_and_activate("t.json", &fixture("json"));
    assert_eq!(messages(&logs), ["json-fixture 4 true"]);
}
