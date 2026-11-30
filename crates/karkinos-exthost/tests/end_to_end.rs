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
    write_frame(&mut input, &Message::Request { id: 1, body: hello() }).unwrap();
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
