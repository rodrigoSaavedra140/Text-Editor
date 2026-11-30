use super::*;
use std::io::Cursor;

fn every_message() -> Vec<Message> {
    let bodies = vec![
        Body::Hello {
            protocol_version: PROTOCOL_VERSION,
            client: "karkinos 0.2.85 — ñandú".to_string(),
        },
        Body::Hello {
            protocol_version: u32::MAX,
            client: String::new(),
        },
        Body::HelloOk {
            protocol_version: PROTOCOL_VERSION,
            host_pid: 4242,
        },
        Body::Ping { nonce: 0 },
        Body::Pong { nonce: u64::MAX },
        Body::Shutdown,
        Body::ShutdownOk,
        Body::Error {
            code: error_code::UNSUPPORTED_PROTOCOL_VERSION,
            message: "versión no soportada".to_string(),
        },
        Body::LoadExtension {
            id: "acme.formatter".to_string(),
            dir: "/home/ñ/.karkinos/extensions/acme.formatter-1.0.0".to_string(),
            main: "./out/extension.js".to_string(),
            cache_dir: "/home/ñ/.cache/karkinos/bytecode".to_string(),
        },
        Body::LoadExtension {
            id: String::new(),
            dir: String::new(),
            main: String::new(),
            cache_dir: String::new(),
        },
        Body::ExtensionLoaded {
            id: "acme.formatter".to_string(),
        },
        Body::Activate {
            id: "acme.formatter".to_string(),
        },
        Body::Activated {
            id: "acme.formatter".to_string(),
            millis: u32::MAX,
        },
        Body::Log {
            level: log_level::ERROR,
            message: "falló — ñ".to_string(),
        },
        Body::Log {
            level: u8::MAX,
            message: String::new(),
        },
    ];
    let mut out = Vec::new();
    for body in bodies {
        out.push(Message::Request {
            id: 7,
            body: body.clone(),
        });
        out.push(Message::Response {
            id: u32::MAX,
            body: body.clone(),
        });
        out.push(Message::Notification { body });
    }
    out
}

fn frame_bytes(msg: &Message) -> Vec<u8> {
    let mut buf = Vec::new();
    write_frame(&mut buf, msg).expect("write to Vec never fails");
    buf
}

// S3: round trip de todos los mensajes, payload y frame.
#[test]
fn every_message_round_trips_through_payload_and_frame() {
    for msg in every_message() {
        let mut payload = Vec::new();
        encode_payload(&msg, &mut payload).unwrap();
        assert_eq!(payload.len(), encoded_len(&msg), "{msg:?}");
        assert_eq!(decode_payload(&payload).unwrap(), msg);

        let frame = frame_bytes(&msg);
        assert_eq!(
            u32::from_le_bytes(frame[..4].try_into().unwrap()) as usize,
            payload.len()
        );
        let mut reader = Cursor::new(frame);
        assert_eq!(read_frame(&mut reader).unwrap(), Some(msg));
        assert_eq!(read_frame(&mut reader).unwrap(), None);
    }
}

// S3: un flujo con varios frames seguidos se lee en orden y termina en EOF limpio.
#[test]
fn consecutive_frames_are_read_in_order_then_clean_eof() {
    let msgs = every_message();
    let mut stream = Vec::new();
    for msg in &msgs {
        write_frame(&mut stream, msg).unwrap();
    }
    let mut reader = Cursor::new(stream);
    for msg in &msgs {
        assert_eq!(read_frame(&mut reader).unwrap().as_ref(), Some(msg));
    }
    assert!(read_frame(&mut reader).unwrap().is_none());
}

// S3: frame truncado (cabecera o payload) devuelve Err.
#[test]
fn truncated_frames_return_err() {
    let frame = frame_bytes(&Message::Request {
        id: 1,
        body: Body::Ping { nonce: 99 },
    });
    for cut in 1..frame.len() {
        let err = read_frame(&mut Cursor::new(&frame[..cut])).unwrap_err();
        assert!(
            matches!(err, ProtocolError::Truncated),
            "cut {cut}: {err:?}"
        );
    }
    // Payload truncado decodificado directamente.
    let payload = &frame[4..];
    for cut in 0..payload.len() {
        assert!(decode_payload(&payload[..cut]).is_err(), "cut {cut}");
    }
}

// S3: longitud declarada mayor que 64 MiB devuelve Err sin reservar memoria.
#[test]
fn oversized_declared_length_returns_err() {
    let mut frame = (MAX_FRAME_LEN + 1).to_le_bytes().to_vec();
    frame.extend_from_slice(&[0; 16]);
    let err = read_frame(&mut Cursor::new(frame)).unwrap_err();
    assert!(matches!(err, ProtocolError::FrameTooLarge(n) if n == MAX_FRAME_LEN + 1));

    let err = read_frame(&mut Cursor::new(u32::MAX.to_le_bytes().to_vec())).unwrap_err();
    assert!(matches!(err, ProtocolError::FrameTooLarge(_)));
}

// S3: una longitud declarada grande pero válida sin datos detrás no reserva 64 MiB y da Err.
#[test]
fn large_valid_length_with_missing_payload_returns_truncated() {
    let frame = MAX_FRAME_LEN.to_le_bytes().to_vec();
    let err = read_frame(&mut Cursor::new(frame)).unwrap_err();
    assert!(matches!(err, ProtocolError::Truncated));
}

// S3: un string con longitud declarada mayor que el payload devuelve Err.
#[test]
fn string_length_past_end_returns_err() {
    let mut payload = Vec::new();
    encode_payload(
        &Message::Notification {
            body: Body::Hello {
                protocol_version: 1,
                client: "abc".into(),
            },
        },
        &mut payload,
    )
    .unwrap();
    // tag mensaje (1) + tag cuerpo (1) + versión (4) → longitud del string.
    payload[6..10].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(
        decode_payload(&payload),
        Err(ProtocolError::PayloadTooShort)
    ));
}

// S3: tags desconocidos devuelven Err.
#[test]
fn unknown_tags_return_err() {
    assert!(matches!(
        decode_payload(&[0xEE]),
        Err(ProtocolError::UnknownMessageTag(0xEE))
    ));
    let mut payload = Vec::new();
    encode_payload(
        &Message::Notification {
            body: Body::Shutdown,
        },
        &mut payload,
    )
    .unwrap();
    payload[1] = 0xEE;
    assert!(matches!(
        decode_payload(&payload),
        Err(ProtocolError::UnknownBodyTag(0xEE))
    ));
}

// S3: UTF-8 inválido devuelve Err.
#[test]
fn invalid_utf8_returns_err() {
    let mut payload = Vec::new();
    encode_payload(
        &Message::Response {
            id: 3,
            body: Body::Error {
                code: 1,
                message: "ab".into(),
            },
        },
        &mut payload,
    )
    .unwrap();
    let len = payload.len();
    payload[len - 2] = 0xFF;
    payload[len - 1] = 0xFE;
    assert!(matches!(
        decode_payload(&payload),
        Err(ProtocolError::InvalidUtf8)
    ));
}

// S3: bytes sobrantes al final de un payload devuelven Err.
#[test]
fn trailing_bytes_return_err() {
    let mut payload = Vec::new();
    encode_payload(
        &Message::Notification {
            body: Body::ShutdownOk,
        },
        &mut payload,
    )
    .unwrap();
    payload.push(0);
    assert!(matches!(
        decode_payload(&payload),
        Err(ProtocolError::TrailingBytes)
    ));
}

// S3: estilo fuzz — ningún prefijo ni byte alterado de ningún frame provoca pánico.
#[test]
fn every_prefix_and_byte_flip_never_panics() {
    for msg in every_message() {
        let frame = frame_bytes(&msg);
        for cut in 0..=frame.len() {
            let _ = read_frame(&mut Cursor::new(&frame[..cut]));
            let _ = decode_payload(&frame[4.min(cut)..cut]);
        }
        for i in 0..frame.len() {
            for flip in [0x01u8, 0x80, 0xFF] {
                let mut bad = frame.clone();
                bad[i] ^= flip;
                let _ = read_frame(&mut Cursor::new(&bad));
                let _ = decode_payload(&bad[4..]);
            }
        }
    }
}

// S3: un error de decodificación tras leer el frame completo no desincroniza el flujo.
#[test]
fn decode_error_leaves_stream_in_sync() {
    let mut stream = vec![1, 0, 0, 0, 0xEE];
    write_frame(
        &mut stream,
        &Message::Notification {
            body: Body::Ping { nonce: 5 },
        },
    )
    .unwrap();
    let mut reader = Cursor::new(stream);
    let err = read_frame(&mut reader).unwrap_err();
    assert!(!err.is_stream_fatal());
    assert_eq!(
        read_frame(&mut reader).unwrap(),
        Some(Message::Notification {
            body: Body::Ping { nonce: 5 }
        })
    );
    assert!(ProtocolError::Truncated.is_stream_fatal());
    assert!(!ProtocolError::PayloadTooShort.is_stream_fatal());
    assert!(ProtocolError::FrameTooLarge(MAX_FRAME_LEN + 1).is_stream_fatal());
}

// S3: un mensaje cuyo payload superaría 64 MiB no se codifica.
#[test]
fn encoding_an_oversized_message_returns_err() {
    let msg = Message::Notification {
        body: Body::Error {
            code: 0,
            message: "x".repeat(MAX_FRAME_LEN as usize),
        },
    };
    assert!(matches!(
        encode_payload(&msg, &mut Vec::new()),
        Err(ProtocolError::FrameTooLarge(_))
    ));
    let mut sink = Vec::new();
    let err = write_frame(&mut sink, &msg).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
    assert!(sink.is_empty(), "nothing is written for a rejected frame");
}

// S3: un payload grande (más de un tramo de lectura) se lee completo y la
// capacidad del buffer no supera la longitud del frame.
#[test]
fn large_frame_reads_fully_without_overallocating() {
    let msg = Message::Response {
        id: 9,
        body: Body::Error {
            code: 2,
            message: "é".repeat(300_000),
        },
    };
    let frame = frame_bytes(&msg);
    let mut buf = Vec::new();
    let got = read_frame_into(&mut Cursor::new(&frame), &mut buf).unwrap();
    assert_eq!(got, Some(msg));
    assert!(buf.capacity() <= frame.len() - 4, "cap {}", buf.capacity());
}

// S5: los tags de los cuerpos de la fase 1 no cambian y los nuevos tienen los
// suyos propios.
#[test]
fn phase_one_tags_are_stable_and_phase_two_tags_are_new() {
    let tag_of = |body: Body| {
        let mut payload = Vec::new();
        encode_payload(&Message::Notification { body }, &mut payload).unwrap();
        payload[1]
    };
    assert_eq!(tag_of(Body::Ping { nonce: 0 }), 3);
    assert_eq!(tag_of(Body::Shutdown), 5);
    assert_eq!(
        tag_of(Body::Error {
            code: 0,
            message: String::new()
        }),
        7
    );
    let s = String::new;
    assert_eq!(
        tag_of(Body::LoadExtension {
            id: s(),
            dir: s(),
            main: s(),
            cache_dir: s()
        }),
        8
    );
    assert_eq!(tag_of(Body::ExtensionLoaded { id: s() }), 9);
    assert_eq!(tag_of(Body::Activate { id: s() }), 10);
    assert_eq!(tag_of(Body::Activated { id: s(), millis: 0 }), 11);
    assert_eq!(
        tag_of(Body::Log {
            level: 0,
            message: s()
        }),
        12
    );
}
