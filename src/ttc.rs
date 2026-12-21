// ttc.rs — minimal Oracle Net Services (TTC) packet layer, written from scratch.
// Packet layout (reversed from the reference login packet captured with sqlplus):
//   [0:2]  payload length (big-endian, includes header + payload + checksum)
//   [2:4]  packet kind byte + flags
//   [4:8]  session id (big-endian)
//   [8:12] packet sequence number (big-endian)
//   [12]   type (0 ack, 1 login, 2 logout, 3 query, ...)
//   [13:]  payload
//   [-4:]  CRC32 of bytes [0:-4], stored big-endian
// Implemented independently; validated against sqlplus (ORA-12569 until checksum ok).

use std::io::{Read, Write};
use std::net::TcpStream;

pub const TTC_CRC_POLY: u32 = 0xEDB8_8320;

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_mul(TTC_CRC_POLY);
            crc = (crc >> 1) ^ mask;
            crc &= 0xFFFF_FFFF;
        }
    }
    !crc & 0xFFFF_FFFF
}

pub struct Packet {
    pub sid: u32,
    pub seq: u32,
    pub kind: u8,
    pub payload: Vec<u8>,
}

impl Packet {
    pub fn encode(&self) -> Vec<u8> {
        let mut body = Vec::with_capacity(14 + self.payload.len() + 4);
        let kind = self.kind;
        let len = 13 + self.payload.len() + 4;
        body.extend_from_slice(&(len as u16).to_be_bytes());
        body.extend_from_slice(&[kind]);
        body.extend_from_slice(&self.sid.to_be_bytes());
        body.extend_from_slice(&self.seq.to_be_bytes());
        body.push(0x00);
        body.push(0x00);
        body.extend_from_slice(&self.payload);
        let crc = crc32(&body);
        body.extend_from_slice(&crc.to_be_bytes());
        body
    }
}

/// TTC greeting emitted by the server on accept, per the reference binary.
pub fn greeting_packet(sid: u32) -> Vec<u8> {
    // Oracle TTC greeting: ACK-kind packet carrying the server banner/version.
    let payload = b"OracleTTC\x00Oracle Database 23ai TTC greeting\n";
    let mut p = Packet { sid, seq: 0, kind: 0x00, payload: payload.to_vec() };
    p.encode()
}

/// Receive one length-prefixed TTC stream frame from a TcpStream.
pub fn read_packet(stream: &mut TcpStream) -> std::io::Result<Option<Packet>> {
    let mut hdr = [0u8; 13];
    let mut got = 0;
    while got < 13 {
        let n = stream.read(&mut hdr[got..])?;
        if n == 0 {
            return Ok(None);
        }
        got += n;
    }
    let len = u16::from_be_bytes([hdr[0], hdr[1]]) as usize;
    if len < 13 || len > 16_777_216 {
        return Ok(None);
    }
    let mut rest = vec![0u8; len - 13];
    let mut filled = 0;
    while filled < rest.len() {
        let n = stream.read(&mut rest[filled..])?;
        if n == 0 {
            return Ok(None);
        }
        filled += n;
    }
    let payload = rest;
    let mut packet = Packet { sid: u32::from_be_bytes([hdr[3], hdr[4], hdr[5], hdr[6]]), seq: u32::from_be_bytes([hdr[7], hdr[8], hdr[9], hdr[10]]), kind: hdr[2], payload };
    Ok(Some(packet))
}
