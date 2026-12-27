//! The ordinary client sends one line. A batch has an explicit byte count
//! followed by UTF-8 lines. An invalid frame closes the session before SQL.
use super::{io, BufRead, Path, Read, UnixStream, Write, MAX_REQUEST};

use super::shared::{Slot, MAPPED};
use std::io::IoSlice;

/// The callback cannot return a borrow of input. It may return replies
/// backed by a separate pool, even when the request is consumed below.
pub(super) fn with_batch<T>(
    header: &str,
    input: &mut io::BufReader<impl Read>,
    scratch: &mut String,
    process: impl FnOnce(usize, &str) -> T,
) -> io::Result<T> {
    let mut fields = header.split_whitespace();
    let invalid = || io::Error::other("invalid batch header");
    let workers = fields
        .next()
        .ok_or_else(invalid)?
        .parse()
        .map_err(|_| invalid())?;
    let bytes: u64 = fields
        .next()
        .ok_or_else(invalid)?
        .parse()
        .map_err(|_| invalid())?;
    if fields.next().is_some() || bytes > MAX_REQUEST {
        return Err(invalid());
    }
    if bytes == 0 {
        return Ok(process(workers, ""));
    }
    // Header and body often arrive together. Even if they arrive
    // separately, the first body read may contain the entire frame.
    let received = input.fill_buf()?;
    if let Some(body) = received.get(..bytes as usize) {
        let text =
            std::str::from_utf8(body).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let result = process(workers, text);
        input.consume(bytes as usize);
        return Ok(result);
    }

    // Keep split UTF-8 sequences together. Grow only as bytes arrive.
    const MAX_IDLE_INPUT: usize = 1024 * 1024;
    scratch.clear();
    if input.take(bytes).read_to_string(scratch)? as u64 != bytes {
        return Err(io::Error::other("incomplete batch"));
    }
    let result = process(workers, scratch);
    if scratch.capacity() > MAX_IDLE_INPUT {
        *scratch = String::new();
    }
    Ok(result)
}

pub(super) fn batch_len(rows: &[&str]) -> usize {
    rows.iter()
        .fold(rows.len().saturating_sub(1), |total, row| {
            total.saturating_add(row.len())
        })
}

/// The wire payload is exactly rows.join("\n"), without the joined allocation.
pub(super) fn write_batch_reply(out: &mut impl Write, rows: &[&str]) -> io::Result<()> {
    const CHUNK: usize = 64;
    let header = (batch_len(rows) as u64).to_be_bytes();
    if rows.is_empty() {
        return out.write_all(&header);
    }
    let mut slices = Vec::with_capacity(2 * CHUNK);
    slices.push(IoSlice::new(&header));
    for (chunk_index, chunk) in rows.chunks(CHUNK).enumerate() {
        for (i, row) in chunk.iter().enumerate() {
            if chunk_index != 0 || i != 0 {
                slices.push(IoSlice::new(b"\n"));
            }
            if !row.is_empty() {
                slices.push(IoSlice::new(row.as_bytes()));
            }
        }
        write_slices(out, &mut slices)?;
        slices.clear();
    }
    Ok(())
}

pub(super) fn write_slices(
    out: &mut impl Write,
    mut pending: &mut [IoSlice<'_>],
) -> io::Result<()> {
    while !pending.is_empty() {
        match out.write_vectored(pending) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => IoSlice::advance_slices(&mut pending, n),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

pub(super) fn write_batch_request(
    out: &mut impl Write,
    workers: usize,
    body: &str,
) -> io::Result<()> {
    let header = format!("@batch {workers} {}\n", body.len());
    if body.is_empty() {
        return out.write_all(header.as_bytes());
    }
    write_slices(
        out,
        &mut [
            IoSlice::new(header.as_bytes()),
            IoSlice::new(body.as_bytes()),
        ],
    )
}

pub(super) fn read_length(socket: &mut UnixStream) -> io::Result<u64> {
    let mut length = [0; 8];
    socket.read_exact(&mut length)?;
    Ok(u64::from_be_bytes(length))
}

fn receive(
    socket: &mut UnixStream,
    out: &mut io::StdoutLock<'_>,
    fail_on_error: bool,
    slot: Option<&Slot>,
) -> io::Result<()> {
    let size = read_length(socket)?;
    if size & MAPPED != 0 {
        let slot = slot.ok_or_else(|| io::Error::other("unexpected shared reply"))?;
        return slot.receive(socket, size & !MAPPED, out);
    }
    let mut body = socket.take(size);
    if fail_on_error && size >= 4 {
        let mut prefix = [0; 4];
        body.read_exact(&mut prefix)?;
        if prefix == *b"ORA-" {
            let mut detail = String::new();
            body.take(MAX_REQUEST).read_to_string(&mut detail)?;
            return Err(io::Error::other(format!("ORA-{detail}")));
        }
        out.write_all(&prefix)?;
    }
    io::copy(&mut body, out)?;
    if body.limit() != 0 {
        return Err(io::Error::other("incomplete response"));
    }
    writeln!(out)?;
    out.flush()
}

pub fn connect(root: &Path) -> io::Result<()> {
    connect_session(root, None, false)
}

pub fn connect_shared(root: &Path, workers: Option<usize>) -> io::Result<()> {
    connect_session(root, workers, true)
}

/// A lost acknowledgement must be reconciled before retry.
pub fn connect_batch(root: &Path, workers: usize) -> io::Result<()> {
    connect_session(root, Some(workers), false)
}

fn connect_session(root: &Path, workers: Option<usize>, shared: bool) -> io::Result<()> {
    let batch = workers.map(|_| read_batch()).transpose()?;
    let mut socket = UnixStream::connect(root.join("primary.sock"))?;
    let slot = shared.then(|| Slot::request(&mut socket)).transpose()?;
    if let (Some(n), Some(body)) = (workers, batch) {
        write_batch_request(&mut socket, n, &body)?;
        return receive(&mut socket, &mut io::stdout().lock(), true, slot.as_ref());
    }
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if line == super::shared::REQUEST.trim_end() {
            return Err(io::Error::other("reserved shared reply handshake"));
        }
        writeln!(socket, "{line}")?;
        receive(&mut socket, &mut out, false, slot.as_ref())?;
    }
    Ok(())
}

fn read_batch() -> io::Result<String> {
    let mut body = String::new();
    let size = io::stdin()
        .lock()
        .take(MAX_REQUEST + 1)
        .read_to_string(&mut body)?;
    if size as u64 > MAX_REQUEST {
        return Err(io::Error::other("oversized batch"));
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_truncated_oversized_and_extra_fields_before_execution() {
        for header in ["2 8", "1 999999999", "2 1 more", "1", "bad 2"] {
            let mut input = io::BufReader::new(&b"abc"[..]);
            assert!(with_batch(header, &mut input, &mut String::new(), |_, _| panic!()).is_err());
        }
        for capacity in [1, 8] {
            let mut input = io::BufReader::with_capacity(capacity, &b"a\xffb"[..]);
            assert!(with_batch("1 3", &mut input, &mut String::new(), |_, _| panic!()).is_err());
        }
    }

    #[test]
    fn borrow_the_received_body_and_leave_the_next_frame() {
        let mut input = io::BufReader::new(&b"abcNEXT"[..]);
        let first = input.fill_buf().unwrap().as_ptr();
        let mut scratch = String::new();
        with_batch("3 3", &mut input, &mut scratch, |workers, body| {
            assert_eq!((workers, body), (3, "abc"));
            assert_eq!(body.as_ptr(), first);
        })
        .unwrap();
        assert_eq!(scratch.capacity(), 0);
        with_batch("1 0", &mut input, &mut scratch, |_, body| {
            assert!(body.is_empty())
        })
        .unwrap();
        assert_eq!(input.buffer(), b"NEXT");
    }

    #[test]
    fn fragmented_utf8_reuses_scratch_and_caps_idle_capacity() {
        let mut scratch = String::new();
        let mut input = io::BufReader::with_capacity(2, "서울café!".as_bytes());
        let first = with_batch("1 6", &mut input, &mut scratch, |_, body| {
            assert_eq!(body, "서울");
            body.as_ptr()
        })
        .unwrap();
        assert_eq!(scratch.as_ptr(), first);
        assert!(scratch.capacity() >= 6);
        with_batch("1 5", &mut input, &mut scratch, |_, body| {
            assert_eq!(body, "café");
            assert_eq!(body.as_ptr(), first);
        })
        .unwrap();
        let mut next = String::new();
        input.read_to_string(&mut next).unwrap();
        assert_eq!(next, "!");
        let data = "x".repeat(1024 * 1024 + 1);
        let mut input = io::BufReader::new(data.as_bytes());
        with_batch("1 1048577", &mut input, &mut scratch, |_, body| {
            assert_eq!(body, data)
        })
        .unwrap();
        assert_eq!(scratch.capacity(), 0);
    }

    #[test]
    fn batch_request_uses_the_utf8_byte_length() {
        let mut output = Vec::new();
        write_batch_request(&mut output, 3, "서울\n").unwrap();
        assert_eq!(output, "@batch 3 7\n서울\n".as_bytes());
        output.clear();
        write_batch_request(&mut output, 1, "").unwrap();
        assert_eq!(output, b"@batch 1 0\n");
    }

    #[test]
    fn vectored_batch_framing_handles_partial_writes_and_chunk_boundaries() {
        let mut empty = Vec::new();
        write_batch_reply(&mut empty, &[]).unwrap();
        assert_eq!(empty, [0; 8]);
        let replies = ["a", "서울", "", "xyz"].repeat(70);
        let expected = replies.join("\n");
        let mut frame = vec![0; 8 + expected.len()];
        write_batch_reply(&mut frame.as_mut_slice(), &replies).unwrap();
        assert_eq!(&frame[..8], &(expected.len() as u64).to_be_bytes());
        assert_eq!(&frame[8..], expected.as_bytes());
        let mut short = &mut frame[..11];
        let err = write_batch_reply(&mut short, &replies).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::WriteZero);
    }
}
