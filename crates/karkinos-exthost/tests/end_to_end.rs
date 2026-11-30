//! Pruebas de extremo a extremo: el cliente real del editor
//! (`karkinos_core::exthost_client`) contra el binario real `karkinos-exthost`.
//!
//! Viven en el crate del host porque Cargo solo expone
//! `CARGO_BIN_EXE_karkinos-exthost` a las pruebas de integración del paquete
//! que define el binario, y garantiza que esté compilado (con el mismo perfil
//! y `CARGO_TARGET_DIR`) antes de ejecutarlas.

use karkinos_core::exthost_client::protocol::{
    error_code, read_frame, write_frame, Body, Message, PROTOCOL_VERSION,
};
use karkinos_core::exthost_client::{ExtensionHostClient, ShutdownStatus};
use std::io::{Cursor, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const HOST: &str = env!("CARGO_BIN_EXE_karkinos-exthost");

/// Espera activa (sin bloquear el canal) hasta recibir la respuesta `id`.
fn wait_for(client: &mut ExtensionHostClient, id: u32) -> Body {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some((_, body)) = client.poll().into_iter().find(|(got, _)| *got == id) {
            return body;
        }
        assert!(Instant::now() < deadline, "no response to request {id}");
        std::thread::yield_now();
    }
}

fn hello() -> Body {
    Body::Hello {
        protocol_version: PROTOCOL_VERSION,
        client: "karkinos-test".into(),
    }
}

fn percentile(sorted: &[Duration], p: f64) -> Duration {
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx]
}

// S3: spawn, handshake, ping y shutdown con código de salida 0.
#[test]
fn spawn_handshake_ping_shutdown_exits_zero() {
    let mut client = ExtensionHostClient::spawn(HOST).unwrap();
    let id = client.request(hello());
    assert_eq!(
        wait_for(&mut client, id),
        Body::HelloOk {
            protocol_version: PROTOCOL_VERSION,
            host_pid: client.pid()
        }
    );
    let id = client.request(Body::Ping { nonce: 0xC0FFEE });
    assert_eq!(wait_for(&mut client, id), Body::Pong { nonce: 0xC0FFEE });
    match client.shutdown().unwrap() {
        ShutdownStatus::Exited(status) => assert_eq!(status.code(), Some(0)),
        ShutdownStatus::Killed => panic!("host did not exit on Shutdown"),
    }
}

// S3: una versión de protocolo desconocida recibe Error y el host sigue vivo.
#[test]
fn unknown_protocol_version_gets_error_and_host_keeps_running() {
    let mut client = ExtensionHostClient::spawn(HOST).unwrap();
    let id = client.request(Body::Hello {
        protocol_version: PROTOCOL_VERSION + 1,
        client: "future".into(),
    });
    match wait_for(&mut client, id) {
        Body::Error { code, .. } => assert_eq!(code, error_code::UNSUPPORTED_PROTOCOL_VERSION),
        other => panic!("expected Error, got {other:?}"),
    }
    let id = client.request(Body::Ping { nonce: 1 });
    assert_eq!(wait_for(&mut client, id), Body::Pong { nonce: 1 });
    assert!(matches!(
        client.shutdown().unwrap(),
        ShutdownStatus::Exited(s) if s.success()
    ));
}

// S3: el host sale con 0 en EOF y su stdout contiene solo frames del protocolo.
#[test]
fn host_exits_zero_on_eof_and_stdout_has_only_frames() {
    let mut child = Command::new(HOST)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = Vec::new();
    write_frame(
        &mut input,
        &Message::Request {
            id: 1,
            body: hello(),
        },
    )
    .unwrap();
    write_frame(
        &mut input,
        &Message::Request {
            id: 2,
            body: Body::Ping { nonce: 3 },
        },
    )
    .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(&input).unwrap();
    drop(stdin); // EOF
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0));

    let mut reader = Cursor::new(output.stdout);
    let mut replies = Vec::new();
    while let Some(msg) = read_frame(&mut reader).expect("stdout must hold only frames") {
        replies.push(msg);
    }
    assert_eq!(replies.len(), 2, "{replies:?}");
    assert_eq!(
        replies[1],
        Message::Response {
            id: 2,
            body: Body::Pong { nonce: 3 }
        }
    );
}

// S3: 1.000 pings; imprime p50/p99 (presupuesto ADR p50 < 1 ms; se exige < 5 ms).
#[test]
fn ping_round_trip_latency_p50_under_5ms() {
    let mut client = ExtensionHostClient::spawn(HOST).unwrap();
    let id = client.request(hello());
    wait_for(&mut client, id);
    // Calentamiento: hilos, páginas y cachés.
    for n in 0..50 {
        let id = client.request(Body::Ping { nonce: n });
        wait_for(&mut client, id);
    }
    let mut samples = Vec::with_capacity(1000);
    for n in 0..1000u64 {
        let start = Instant::now();
        let id = client.request(Body::Ping { nonce: n });
        assert_eq!(wait_for(&mut client, id), Body::Pong { nonce: n });
        samples.push(start.elapsed());
    }
    samples.sort();
    let p50 = percentile(&samples, 0.50);
    let p99 = percentile(&samples, 0.99);
    println!(
        "exthost ping round trip over 1000 requests: p50 = {:?}, p99 = {:?}, min = {:?}, max = {:?} (ADR budget p50 < 1 ms)",
        p50,
        p99,
        samples[0],
        samples[samples.len() - 1]
    );
    assert!(p50 < Duration::from_millis(5), "p50 {p50:?}");
    client.shutdown().unwrap();
}

// S3/ADR: tiempo hasta host listo (spawn + handshake); presupuesto < 30 ms.
#[test]
fn host_ready_time_is_reported() {
    let mut samples = Vec::new();
    for _ in 0..10 {
        let start = Instant::now();
        let mut client = ExtensionHostClient::spawn(HOST).unwrap();
        let id = client.request(hello());
        assert!(matches!(wait_for(&mut client, id), Body::HelloOk { .. }));
        samples.push(start.elapsed());
        client.shutdown().unwrap();
    }
    samples.sort();
    println!(
        "exthost ready (spawn + handshake) over 10 runs: min = {:?}, median = {:?}, max = {:?} (ADR budget < 30 ms)",
        samples[0],
        percentile(&samples, 0.5),
        samples[samples.len() - 1]
    );
    // Holgura para CI lenta; el presupuesto real se informa arriba.
    assert!(percentile(&samples, 0.5) < Duration::from_millis(500));
}

// ---------------------------------------------------------------------------
// S5: runtime de JavaScript a través del binario real
// ---------------------------------------------------------------------------

mod common;

use common::{cache_extension, fixture, TempDir};
use karkinos_core::exthost_client::protocol::log_level;
use karkinos_core::exthost_client::NOTIFICATION_ID;

/// Como [`wait_for`], pero conserva las notificaciones recibidas antes.
fn wait_collecting(client: &mut ExtensionHostClient, id: u32) -> (Body, Vec<Body>) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut notifications = Vec::new();
    loop {
        for (got, body) in client.poll() {
            if got == NOTIFICATION_ID {
                notifications.push(body);
            } else if got == id {
                return (body, notifications);
            }
        }
        assert!(Instant::now() < deadline, "no response to request {id}");
        std::thread::sleep(Duration::from_micros(50));
    }
}

fn load(id: &str, dir: &str, cache_dir: &str) -> Body {
    Body::LoadExtension {
        id: id.into(),
        dir: dir.into(),
        main: "extension.js".into(),
        cache_dir: cache_dir.into(),
    }
}

fn started() -> ExtensionHostClient {
    let mut client = ExtensionHostClient::spawn(HOST).unwrap();
    let id = client.request(hello());
    assert!(matches!(wait_for(&mut client, id), Body::HelloOk { .. }));
    client
}

// S5: `console.log` dentro del host llega al editor como notificación `Log`,
// y `Activate` responde `Activated`.
#[test]
fn console_log_arrives_as_log_notification_through_the_process() {
    let mut client = started();
    let id = client.request(load("e2e.console", &fixture("console"), ""));
    let (reply, logs) = wait_collecting(&mut client, id);
    assert_eq!(
        reply,
        Body::ExtensionLoaded {
            id: "e2e.console".into()
        }
    );
    assert_eq!(logs.len(), 4, "{logs:?}");
    assert_eq!(
        logs[0],
        Body::Log {
            level: log_level::LOG,
            message: "hello 42 { a: 1 } [ 1, 'x' ]".into()
        }
    );
    let id = client.request(Body::Activate {
        id: "e2e.console".into(),
    });
    let (reply, logs) = wait_collecting(&mut client, id);
    assert!(matches!(reply, Body::Activated { .. }), "{reply:?}");
    assert_eq!(
        logs,
        vec![Body::Log {
            level: log_level::LOG,
            message: "activated ok 7".into()
        }]
    );
    assert!(matches!(
        client.shutdown().unwrap(),
        ShutdownStatus::Exited(s) if s.success()
    ));
}

// S5: el watchdog detiene un bucle infinito con TIMEOUT y el proceso sigue
// respondiendo `Ping`.
#[test]
fn watchdog_timeout_then_host_keeps_answering_ping() {
    let mut client = started();
    let id = client.request(load("e2e.loop", &fixture("loop"), ""));
    assert_eq!(
        wait_for(&mut client, id),
        Body::ExtensionLoaded {
            id: "e2e.loop".into()
        }
    );
    let id = client.request(Body::Activate {
        id: "e2e.loop".into(),
    });
    match wait_collecting(&mut client, id).0 {
        Body::Error { code, .. } => assert_eq!(code, error_code::TIMEOUT),
        other => panic!("expected TIMEOUT, got {other:?}"),
    }
    assert!(client.is_running());
    let id = client.request(Body::Ping { nonce: 77 });
    assert_eq!(wait_for(&mut client, id), Body::Pong { nonce: 77 });
    assert!(matches!(
        client.shutdown().unwrap(),
        ShutdownStatus::Exited(s) if s.success()
    ));
}

/// Un proceso nuevo: carga y activa; devuelve (carga, `Activated.millis`, total).
fn activation_in_fresh_host(ext: &str, cache_dir: &str) -> (Duration, u32, Duration) {
    let mut client = started();
    let start = Instant::now();
    let id = client.request(load("e2e.cache", ext, cache_dir));
    let (reply, _) = wait_collecting(&mut client, id);
    let loaded = start.elapsed();
    assert_eq!(
        reply,
        Body::ExtensionLoaded {
            id: "e2e.cache".into()
        }
    );
    let id = client.request(Body::Activate {
        id: "e2e.cache".into(),
    });
    let (reply, logs) = wait_collecting(&mut client, id);
    let total = start.elapsed();
    let Body::Activated { millis, .. } = reply else {
        panic!("expected Activated, got {reply:?}");
    };
    assert_eq!(logs.len(), 1, "{logs:?}");
    client.shutdown().unwrap();
    (loaded, millis, total)
}

// S5: informa los tiempos de activación con y sin caché de bytecode
// (presupuesto ADR con caché < 50 ms; se exige solo que la caché gane).
#[test]
fn activation_times_with_and_without_bytecode_cache_are_reported() {
    let tmp = TempDir::new("e2e-cache");
    let ext = cache_extension(&tmp);
    let cache = TempDir::new("e2e-cache-dir");
    let cold = activation_in_fresh_host(&ext, &cache.str());
    let mut none = Vec::new();
    let mut warm = Vec::new();
    for _ in 0..3 {
        none.push(activation_in_fresh_host(&ext, ""));
        warm.push(activation_in_fresh_host(&ext, &cache.str()));
    }
    none.sort();
    warm.sort();
    let show = |(load, millis, total): (Duration, u32, Duration)| {
        format!("load {load:?} + activate {millis} ms = {total:?}")
    };
    println!("exthost activation, 2.3 MiB extension, fresh process each run (median of 3):");
    println!("  no cache:   {}", show(none[1]));
    println!("  cold cache: {}", show(cold));
    println!("  warm cache: {}", show(warm[1]));
    assert!(warm[1].2 < none[1].2, "warm {warm:?} vs none {none:?}");
}
