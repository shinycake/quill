//! Header fields and flags zbus does not know (RUSTSEC-2026-0724, the patch in
//! third_party/zbus): a peer at the other end of a socket pair, without a bus,
//! sends messages byte for byte and reads the answers. They are Quill's own
//! tests, so they also fail when the patched copy is no longer the one in use.

use async_io::Async;
use futures_lite::{StreamExt, future::block_on};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use zbus::message::{Flags, Message};
use zbus::{Connection, MessageStream, connection::Builder};

const CALL: u8 = 1;
const RETURN: u8 = 2;
const SERIAL: u32 = 77;
const UNKNOWN: u8 = 10;

/// A field with a string, an object path or anything else as long as a string.
fn text(code: u8, kind: u8, value: &str) -> Vec<u8> {
    let mut field = vec![code, 1, kind, 0];
    field.extend((value.len() as u32).to_le_bytes());
    field.extend(value.as_bytes());
    field.push(0);
    field
}

fn number(code: u8, kind: u8, value: u32) -> Vec<u8> {
    let mut field = vec![code, 1, kind, 0];
    field.extend(value.to_le_bytes());
    field
}

/// A little-endian message of these fields, without a body.
fn message(kind: u8, flags: u8, fields: &[Vec<u8>]) -> Vec<u8> {
    let mut array = Vec::new();
    for field in fields {
        array.resize(array.len().next_multiple_of(8), 0);
        array.extend(field);
    }
    let mut bytes = vec![b'l', kind, flags, 1];
    bytes.extend(0u32.to_le_bytes());
    bytes.extend(SERIAL.to_le_bytes());
    bytes.extend((array.len() as u32).to_le_bytes());
    bytes.extend(array);
    bytes.resize(bytes.len().next_multiple_of(8), 0);
    bytes
}

/// A call every connection answers, with `more` before its last field.
fn ping(flags: u8, more: &[Vec<u8>]) -> Vec<u8> {
    let mut fields = vec![
        text(1, b'o', "/"),
        text(2, b's', "org.freedesktop.DBus.Peer"),
    ];
    fields.extend_from_slice(more);
    fields.push(text(3, b's', "Ping"));
    message(CALL, flags, &fields)
}

/// The next message the peer gets, whole.
fn receive(peer: &mut UnixStream) -> Vec<u8> {
    let mut bytes = vec![0; 16];
    peer.read_exact(&mut bytes).expect("a message");
    let at = |bytes: &[u8], at: usize| {
        u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes")) as usize
    };
    let whole = (16 + at(&bytes, 12)).next_multiple_of(8) + at(&bytes, 4);
    bytes.resize(whole, 0);
    peer.read_exact(&mut bytes[16..]).expect("the rest of it");
    bytes
}

/// A connection with its messages, and the peer at the other end.
fn connect() -> (Connection, MessageStream, UnixStream) {
    let (ours, peer) = UnixStream::pair().expect("a socket pair");
    let socket = Async::new(ours).expect("a socket");
    let guid = "0123456789abcdef0123456789abcdef";
    // With something to serve, it is built once it takes calls.
    let builder = Builder::authenticated_socket(socket, guid).expect("a builder");
    let builder = builder.serve_at("/", zbus::fdo::ObjectManager);
    let connection = block_on(builder.expect("served").build()).expect("a connection");
    let stream = MessageStream::from(&connection);
    (connection, stream, peer)
}

/// What the connection reads when the peer sends `bytes`.
fn read(bytes: &[u8]) -> zbus::Result<Message> {
    let (_connection, mut stream, mut peer) = connect();
    peer.write_all(bytes).expect("sent");
    block_on(stream.next()).expect("a message or an error")
}

/// Fields of an unknown code with values of every shape.
fn unknown_fields() -> Vec<Vec<u8>> {
    vec![
        text(UNKNOWN, b's', "new"),
        text(255, b'o', "/new"),
        number(UNKNOWN, b'u', 7),
        // A file descriptor that did not come with the message, alone, in a
        // variant, in a structure, in an array and in a dictionary.
        number(UNKNOWN, b'h', 7),
        vec![UNKNOWN, 1, b'v', 0, 1, b'h', 0, 0, 7, 0, 0, 0],
        vec![UNKNOWN, 4, b'(', b'h', b'y', b')', 0, 0, 7, 0, 0, 0, 1],
        vec![
            UNKNOWN, 2, b'a', b'h', 0, 0, 0, 0, 8, 0, 0, 0, 7, 0, 0, 0, 8, 0, 0, 0,
        ],
        [
            &[UNKNOWN, 5, b'a', b'{', b'y', b'h', b'}', 0][..],
            &[8, 0, 0, 0, 0, 0, 0, 0],
            &[1, 0, 0, 0, 7, 0, 0, 0],
        ]
        .concat(),
    ]
}

#[test]
fn a_field_of_an_unknown_code_is_ignored() {
    let all = unknown_fields();
    for more in all.iter().map(std::slice::from_ref).chain([&all[..]]) {
        let message = read(&ping(0, more)).unwrap_or_else(|e| panic!("{more:?}: {e}"));
        let header = message.header();
        assert_eq!(header.path().map(|path| path.as_str()), Some("/"));
        let interface = header.interface().map(|name| name.as_str());
        assert_eq!(interface, Some("org.freedesktop.DBus.Peer"));
        assert_eq!(header.member().map(|name| name.as_str()), Some("Ping"));
        assert_eq!(header.primary().serial_num().get(), SERIAL);
        assert!(header.destination().is_none() && header.unix_fds().is_none());
    }
}

#[test]
fn an_unknown_flag_is_ignored_and_the_known_ones_stay() {
    let message = read(&ping(0x80 | 0x08 | Flags::NoAutoStart as u8, &[])).expect("read");
    assert_eq!(message.primary_header().flags(), Flags::NoAutoStart);
    assert_eq!(
        message.header().member().map(|name| name.as_str()),
        Some("Ping")
    );
}

#[test]
fn the_connection_still_answers_after_such_messages() {
    let (_connection, mut stream, mut peer) = connect();
    for bytes in [
        ping(0, &unknown_fields()),
        ping(0xf8, &[]),
        ping(0xf8, &unknown_fields()),
        ping(0, &[]),
    ] {
        peer.write_all(&bytes).expect("sent");
        let read = block_on(stream.next()).expect("a message or an error");
        assert!(read.is_ok(), "{read:?}");
        let answer = receive(&mut peer);
        assert_eq!(answer[1], RETURN);
        assert_eq!(answer[16..24], number(5, b'u', SERIAL));
    }
}

#[test]
fn a_malformed_field_is_still_an_error() {
    for field in [
        // The code that is never valid.
        text(0, b's', "zero"),
        // A known field of another type, and a name that is none.
        number(6, b'u', 7),
        text(6, b's', "not a name"),
        // Unknown ones: a string and an array past the end of the fields.
        vec![UNKNOWN, 1, b's', 0, 0xff, 0, 0, 0, b'a', 0],
        vec![UNKNOWN, 2, b'a', b'y', 0, 0, 0, 0, 0xff, 0, 0, 0, 1],
        // No type, half a type, a string that is not UTF-8, a boolean of 2.
        vec![UNKNOWN, 0, 0],
        vec![UNKNOWN, 1, b'(', 0, 0, 0, 0, 0],
        vec![UNKNOWN, 1, b's', 0, 1, 0, 0, 0, 0xff, 0],
        number(UNKNOWN, b'b', 2),
    ] {
        // The last one, so that nothing after it can be taken for its end.
        let bytes = message(CALL, 0, &[text(1, b'o', "/"), text(3, b's', "Ping"), field]);
        assert!(read(&bytes).is_err(), "{bytes:?}");
    }
}
