use super::*;
use karkinos_exthost_protocol::{
    error_code, read_frame, write_frame, Body, Message, MAX_FRAME_LEN, PROTOCOL_VERSION,
};
use std::io::Cursor;

fn request(id: u32, body: Body) -> Message {
    Message::Request { id, body }
}

/// `handle` con un solo mensaje de salida como mucho (fase 1: sin `Log`).
trait HandleOne {
    fn handle_one(&mut self, msg: Message) -> Option<Message>;
}

impl HandleOne for Host {
    fn handle_one(&mut self, msg: Message) -> Option<Message> {
        let mut out = Vec::new();
        self.handle(msg, &mut out);
        assert!(out.len() <= 1, "{out:?}");
        out.pop()
    }
}

fn frames(msgs: &[Message]) -> Vec<u8> {
    let mut out = Vec::new();
    for m in msgs {
        write_frame(&mut out, m).unwrap();
    }
    out
}

fn read_all(bytes: Vec<u8>) -> Vec<Message> {
    let mut r = Cursor::new(bytes);
    let mut out = Vec::new();
    while let Some(m) = read_frame(&mut r).expect("host output must be valid frames only") {
        out.push(m);
    }
    out
}

// S3: Hello con la versión correcta → HelloOk con el pid del host.
#[test]
fn hello_with_current_version_returns_hello_ok_with_pid() {
    let mut host = Host::new(1234);
    let reply = host.handle_one(request(
        1,
        Body::Hello {
            protocol_version: PROTOCOL_VERSION,
            client: "test".into(),
        },
    ));
    assert_eq!(
        reply,
        Some(Message::Response {
            id: 1,
            body: Body::HelloOk {
                protocol_version: PROTOCOL_VERSION,
                host_pid: 1234
            }
        })
    );
    assert!(!host.should_exit());
}

// S3: Hello con otra versión → Error con UNSUPPORTED_PROTOCOL_VERSION.
#[test]
fn hello_with_unknown_version_returns_error() {
    let mut host = Host::new(1);
    let reply = host.handle_one(request(
        2,
        Body::Hello {
            protocol_version: PROTOCOL_VERSION + 1,
            client: "future".into(),
        },
    ));
    match reply {
        Some(Message::Response {
            id: 2,
            body: Body::Error { code, message },
        }) => {
            assert_eq!(code, error_code::UNSUPPORTED_PROTOCOL_VERSION);
            assert!(
                message.contains(&(PROTOCOL_VERSION + 1).to_string()),
                "{message}"
            );
        }
        other => panic!("unexpected reply {other:?}"),
    }
    assert!(!host.should_exit());
}

// S3: Ping → Pong con el mismo nonce.
#[test]
fn ping_returns_pong_with_same_nonce() {
    let mut host = Host::new(1);
    assert_eq!(
        host.handle_one(request(
            3,
            Body::Ping {
                nonce: u64::MAX - 1
            }
        )),
        Some(Message::Response {
            id: 3,
            body: Body::Pong {
                nonce: u64::MAX - 1
            }
        })
    );
}

// S3: Shutdown → ShutdownOk y el host pide salir.
#[test]
fn shutdown_returns_shutdown_ok_and_requests_exit() {
    let mut host = Host::new(1);
    assert_eq!(
        host.handle_one(request(4, Body::Shutdown)),
        Some(Message::Response {
            id: 4,
            body: Body::ShutdownOk
        })
    );
    assert!(host.should_exit());
}

// S3: un request con un cuerpo que no es petición → Error, sin salir.
#[test]
fn request_with_reply_body_returns_unexpected_request_error() {
    let mut host = Host::new(1);
    for body in [
        Body::Pong { nonce: 1 },
        Body::ShutdownOk,
        Body::HelloOk {
            protocol_version: 1,
            host_pid: 1,
        },
        Body::Error {
            code: 0,
            message: String::new(),
        },
    ] {
        match host.handle_one(request(5, body)) {
            Some(Message::Response {
                id: 5,
                body: Body::Error { code, .. },
            }) => assert_eq!(code, error_code::UNEXPECTED_REQUEST),
            other => panic!("unexpected reply {other:?}"),
        }
    }
    assert!(!host.should_exit());
}

// S3: respuestas y notificaciones entrantes no generan salida en la fase 1.
#[test]
fn responses_and_notifications_are_ignored() {
    let mut host = Host::new(1);
    assert_eq!(
        host.handle_one(Message::Notification {
            body: Body::Ping { nonce: 1 }
        }),
        None
    );
    assert_eq!(
        host.handle_one(Message::Response {
            id: 1,
            body: Body::Shutdown
        }),
        None
    );
    assert!(!host.should_exit());
}

// S3: el bucle responde en orden, se detiene tras Shutdown y no lee lo que sigue.
#[test]
fn run_answers_in_order_and_stops_after_shutdown() {
    let input = frames(&[
        request(
            1,
            Body::Hello {
                protocol_version: PROTOCOL_VERSION,
                client: "c".into(),
            },
        ),
        request(2, Body::Ping { nonce: 7 }),
        request(3, Body::Shutdown),
        request(4, Body::Ping { nonce: 8 }),
    ]);
    let mut out = Vec::new();
    run(&mut Host::new(55), Cursor::new(input), &mut out).unwrap();
    assert_eq!(
        read_all(out),
        vec![
            Message::Response {
                id: 1,
                body: Body::HelloOk {
                    protocol_version: PROTOCOL_VERSION,
                    host_pid: 55
                }
            },
            Message::Response {
                id: 2,
                body: Body::Pong { nonce: 7 }
            },
            Message::Response {
                id: 3,
                body: Body::ShutdownOk
            },
        ]
    );
}

// S3: EOF limpio termina el bucle con Ok y sin salida.
#[test]
fn run_returns_ok_on_eof() {
    let mut out = Vec::new();
    run(&mut Host::new(1), Cursor::new(Vec::new()), &mut out).unwrap();
    assert!(out.is_empty());
}

// S3: un frame que no decodifica se salta y el bucle sigue sincronizado.
#[test]
fn run_skips_undecodable_frame_and_continues() {
    let mut input = vec![1, 0, 0, 0, 0xEE];
    input.extend(frames(&[request(9, Body::Ping { nonce: 1 })]));
    let mut out = Vec::new();
    run(&mut Host::new(1), Cursor::new(input), &mut out).unwrap();
    assert_eq!(
        read_all(out),
        vec![Message::Response {
            id: 9,
            body: Body::Pong { nonce: 1 }
        }]
    );
}

// S3: un flujo roto (frame demasiado grande o truncado) termina con Err.
#[test]
fn run_returns_err_on_broken_stream() {
    let oversized = (MAX_FRAME_LEN + 1).to_le_bytes().to_vec();
    assert!(run(&mut Host::new(1), Cursor::new(oversized), Vec::new()).is_err());
    let truncated = vec![10, 0, 0, 0, 1, 2];
    assert!(run(&mut Host::new(1), Cursor::new(truncated), Vec::new()).is_err());
}
