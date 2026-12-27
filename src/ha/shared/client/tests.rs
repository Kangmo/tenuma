use super::*;
use crate::ha::shared::{ACK, MAPPED, MIN_BYTES};
use std::io::{BufRead, Write};

fn pair(limit: usize) -> (SharedClient, Slot, UnixStream) {
    let (server, peer) = UnixStream::pair().unwrap();
    server
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let writer = Slot::offer(&server, MIN_BYTES).unwrap();
    let slot = Slot::reader(super::super::rights::receive(&peer).unwrap()).unwrap();
    let client = SharedClient {
        socket: Some(peer),
        inline: Vec::new(),
        limit,
        slot,
    };
    (client, writer, server)
}

#[test]
fn callback_finishes_before_ack_and_borrows_the_read_only_mapping() {
    let (mut client, mut writer, mut server) = pair(0);
    let pointer = client.slot.address as *const u8;
    let data = "x".repeat(MIN_BYTES);
    let length = writer.store(&[&data]).unwrap();
    server.write_all(&length.to_be_bytes()).unwrap();
    let mut input = io::BufReader::new(server);
    client
        .query("status", |reply| {
            assert_eq!(reply.bytes().as_ptr(), pointer);
            assert_eq!(reply.bytes(), data.as_bytes());
            let mut request = String::new();
            input.read_line(&mut request).unwrap();
            assert_eq!(request, "status\n");
            input.get_ref().set_nonblocking(true).unwrap();
            assert_eq!(
                input.read(&mut [0]).unwrap_err().kind(),
                io::ErrorKind::WouldBlock
            );
        })
        .unwrap();
    assert_eq!(client.inline.capacity(), 0);
    let mut ack = [0];
    input.read_exact(&mut ack).unwrap();
    assert_eq!(ack, [ACK]);
}

#[test]
fn unwinding_consumer_closes_session_without_ack() {
    let (mut client, mut writer, mut server) = pair(0);
    let length = writer.store(&[&"a".repeat(MIN_BYTES)]).unwrap();
    server.write_all(&length.to_be_bytes()).unwrap();
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        client.query("status", |_| panic!("cancel")).unwrap();
    }));
    assert!(panic.is_err());
    let mut sent = Vec::new();
    server.read_to_end(&mut sent).unwrap();
    assert_eq!(sent, b"status\n");
    assert!(client.query("status", |_| panic!()).is_err());
}

#[test]
fn reject_invalid_frames_before_callback_and_never_resume_them() {
    for header in [MAPPED, MAPPED | (MIN_BYTES + 1) as u64, u64::MAX, 5, 4] {
        let (mut client, _slot, mut server) = pair(4);
        server.write_all(&header.to_be_bytes()).unwrap();
        server.shutdown(std::net::Shutdown::Write).unwrap();
        assert!(client.query("status", |_| panic!()).is_err());
        assert!(client.query("status", |_| panic!()).is_err());
    }
}

#[test]
fn inline_replies_reuse_storage_and_hide_previous_suffixes() {
    let (mut client, _slot, mut server) = pair(5);
    let mut pointer = None;
    for payload in ["hello", "a", "", "again"] {
        server
            .write_all(&(payload.len() as u64).to_be_bytes())
            .unwrap();
        server.write_all(payload.as_bytes()).unwrap();
        client
            .query("status", |reply| {
                assert!(matches!(reply, SharedReply::Inline(_)));
                let bytes = reply.bytes();
                assert_eq!(bytes, payload.as_bytes());
                assert_eq!(*pointer.get_or_insert(bytes.as_ptr()), bytes.as_ptr());
            })
            .unwrap();
    }
}
