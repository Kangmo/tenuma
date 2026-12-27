// ttc.rs — Oracle Net (TNS) wire framing for the server.
//
// Packet layout — primary-source confirmed 2026-12-23 (see oracle-rust-exp.md,
// "M9 wire format — CONFIRMED"):
//   [0:2]  total packet length, big-endian, includes this 8-byte header
//   [2:4]  checksum, big-endian (0 = not used; the sqlplus capture shows 0000)
//   [4]    packet type (0x01 = CONNECT, per the capture and nsdwrite's type)
//   [5]    flags
//   [6:8]  reserved (0 in the capture)
//   [8:]   body
//
// Evidence: nsprecv parses exactly these fields (big-endian u16 reads at
// offsets 0/2/6, type byte at 4, flags bit 0x20 at 5); the captured sqlplus
// CONNECT (271 B) starts `010f 0000 01 00 0000 0140 ...`; nsdo enforces a
// minimum of 8 bytes. Oracle Net is client-first: the server sends NO
// unsolicited greeting — the old greeting here caused ORA-12569.
//
// The previous fabricated format (13-byte header with session id, sequence
// number, and a CRC32 trailer) matched nothing in the reference binaries and
// was removed.

use std::io::Read;
use std::net::TcpStream;

/// Fixed TNS header size in bytes (length, checksum, type, flags, reserved).
pub const TNS_HEADER_LEN: usize = 8;

/// Largest legal packet: the length field is a big-endian u16.
pub const TNS_MAX_PACKET_LEN: usize = u16::MAX as usize;

/// Packet type of the client's CONNECT (capture byte [4] = 0x01; nsdwrite
/// passes transport type 1 on the send path that produced the capture).
pub const TNS_TYPE_CONNECT: u8 = 0x01;

/// Server response type — RE candidate: nssndrsp passes transport type 9 to
/// nssend (the same argument slot nsdwrite fills with 1 = CONNECT). Not yet
/// confirmed at the socket-transport level; the M9 iteration loop tests this
/// value live against sqlplus.
pub const TNS_TYPE_RESPONSE: u8 = 0x09;

/// One decoded TNS packet: header fields plus the body.
pub struct TnsPacket {
    pub checksum: u16,
    pub packet_type: u8,
    pub flags: u8,
    pub body: Vec<u8>,
}

/// Read one length-prefixed TNS packet. `Ok(None)` = clean EOF before the
/// next packet started; `Err` = truncated packet or socket error.
pub fn read_tns_packet(stream: &mut TcpStream) -> std::io::Result<Option<TnsPacket>> {
    let Some(header) = read_fill(stream, TNS_HEADER_LEN)? else {
        return Ok(None);
    };
    let total_len = u16::from_be_bytes([header[0], header[1]]) as usize;
    if total_len < TNS_HEADER_LEN || total_len > TNS_MAX_PACKET_LEN {
        return Ok(None); // malformed framing — drop the session
    }
    let body = match read_fill(stream, total_len - TNS_HEADER_LEN)? {
        Some(body) => body,
        None => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "packet truncated after header",
            ));
        }
    };
    Ok(Some(TnsPacket {
        checksum: u16::from_be_bytes([header[2], header[3]]),
        packet_type: header[4],
        flags: header[5],
        body,
    }))
}

/// TNS header checksum (client `nsck16`, disassembled 0x2290dd0): one's-
/// complement sum of the 8 header bytes as little-endian 16-bit words,
/// carry-folded, returned inverted. The client verifies it against the
/// field at bytes [6:8] (computed with [6:8] zeroed).
fn tns_checksum(header: &[u8; TNS_HEADER_LEN]) -> u16 {
    let mut sum: u32 = 0;
    for pair in header.chunks_exact(2) {
        sum += ((pair[1] as u32) << 8) | pair[0] as u32;
        if sum & 0x10000 != 0 {
            sum -= 0xFFFF;
        }
    }
    !(sum as u16)
}

/// Encode a TNS packet: 8-byte header (length, full-packet checksum,
/// type, flags, header checksum) followed by body. The [2:4] field is the
/// nsck16 checksum over the whole packet (nspsend, context flag 0x10 path);
/// [6:8] is the nsck16 checksum over the header only. ORACLE_TNS_FIELD24
/// overrides [2:4] for the M9 probe.
pub fn encode_tns_packet(packet_type: u8, flags: u8, body: &[u8]) -> Vec<u8> {
    let total_len = TNS_HEADER_LEN + body.len();
    let mut header = [0u8; TNS_HEADER_LEN];
    header[0..2].copy_from_slice(&(total_len as u16).to_be_bytes());
    header[4] = packet_type;
    header[5] = flags;
    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(&header);
    out.extend_from_slice(body);
    // [2:4]: full-packet checksum, computed with [2:4] and [6:8] zeroed.
    let full_ck = tns_checksum_slice(&out);
    out[2..4].copy_from_slice(&full_ck.to_be_bytes());
    if let Ok(v) = std::env::var("ORACLE_TNS_FIELD24") {
        if let Ok(f) = u16::from_str_radix(v.trim(), 16) {
            out[2..4].copy_from_slice(&f.to_be_bytes());
        }
    }
    // [6:8]: header-only checksum, computed over the header WITH [2:4] set
    // (nspsend order: [2:4] first, then [6:8]).
    let mut header2 = header;
    header2[2..4].copy_from_slice(&out[2..4]);
    let header_ck = tns_checksum(&header2);
    out[6..8].copy_from_slice(&header_ck.to_be_bytes());
    out
}

/// nsck16 over an arbitrary even/odd-length byte slice (odd trailing byte
/// is padded with a zero high byte, per the disassembly).
fn tns_checksum_slice(data: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    let mut i = 0;
    while i + 1 < data.len() {
        sum += ((data[i + 1] as u32) << 8) | data[i] as u32;
        if sum & 0x10000 != 0 {
            sum -= 0xFFFF;
        }
        i += 2;
    }
    if i < data.len() {
        // Odd trailing byte: low byte of a zero-padded word.
        sum += data[i] as u32;
        if sum & 0x10000 != 0 {
            sum -= 0xFFFF;
        }
    }
    !(sum as u16)
}

/// Fill `len` bytes from the stream. `Ok(None)` only on clean EOF before any
/// byte arrived; a mid-buffer EOF is an error (truncated packet).
fn read_fill(stream: &mut TcpStream, len: usize) -> std::io::Result<Option<Vec<u8>>> {
    let mut buf = vec![0u8; len];
    let mut filled = 0;
    while filled < len {
        let n = stream.read(&mut buf[filled..])?;
        if n == 0 {
            if filled == 0 {
                return Ok(None);
            }
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "connection closed mid-packet",
            ));
        }
        filled += n;
    }
    Ok(Some(buf))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_roundtrip_matches_capture_header() {
        // The captured sqlplus CONNECT header bytes: length 271 BE, type 1,
        // flags 0. The checksum fields are now computed (nsck16), not zero.
        let body = vec![0xABu8; 271 - TNS_HEADER_LEN];
        let encoded = encode_tns_packet(TNS_TYPE_CONNECT, 0, &body);
        assert_eq!(&encoded[0..2], &[0x01, 0x0f]); // 271 = 0x010f
        assert_eq!(encoded[4], TNS_TYPE_CONNECT);
        assert_eq!(encoded[5], 0);
        assert_eq!(encoded.len(), 271);
        // [6:8] must verify: zero it, recompute over the header, match.
        let mut header = [0u8; TNS_HEADER_LEN];
        header.copy_from_slice(&encoded[0..8]);
        let stored = u16::from_be_bytes([encoded[6], encoded[7]]);
        header[6..8].copy_from_slice(&[0, 0]);
        assert_eq!(tns_checksum(&header), stored);
        // [2:4] must verify: zero both checksum fields, recompute over all.
        let mut packet = encoded.clone();
        packet[2..4].copy_from_slice(&[0, 0]);
        packet[6..8].copy_from_slice(&[0, 0]);
        let stored_full = u16::from_be_bytes([encoded[2], encoded[3]]);
        assert_eq!(tns_checksum_slice(&packet), stored_full);
    }

    #[test]
    fn empty_body_encodes_to_header_only() {
        let encoded = encode_tns_packet(TNS_TYPE_RESPONSE, 0, &[]);
        assert_eq!(encoded.len(), TNS_HEADER_LEN);
        assert_eq!(&encoded[0..2], &[0x00, 0x08]);
        assert_eq!(encoded[4], TNS_TYPE_RESPONSE);
        assert_eq!(encoded[5], 0);
        let mut header = [0u8; TNS_HEADER_LEN];
        header.copy_from_slice(&encoded);
        let stored = u16::from_be_bytes([encoded[6], encoded[7]]);
        header[6..8].copy_from_slice(&[0, 0]);
        assert_eq!(tns_checksum(&header), stored);
    }
}
