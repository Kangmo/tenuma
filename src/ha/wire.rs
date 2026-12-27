//! The ordinary client sends one line. A batch has an explicit byte count
//! followed by UTF-8 lines. An invalid frame closes the session before SQL.
use super::{io, BufRead, Path, Read, UnixStream, Write, MAX_REQUEST};

pub(super) fn read_batch(header: &str, input: &mut impl Read) -> io::Result<(usize, String)> {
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
    let mut body = String::new();
    if input.take(bytes).read_to_string(&mut body)? as u64 != bytes {
        return Err(io::Error::other("incomplete batch"));
    }
    Ok((workers, body))
}

pub(super) fn batch_len(rows: &[&str]) -> usize {
    rows.iter().map(|row| row.len()).sum::<usize>() + rows.len().saturating_sub(1)
}

/// The wire payload is exactly rows.join("\n"), without the joined allocation.
pub(super) fn write_batch_reply(out: &mut impl Write, rows: &[&str]) -> io::Result<()> {
    use std::io::IoSlice;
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
        let mut pending = slices.as_mut_slice();
        while !pending.is_empty() {
            match out.write_vectored(pending) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => IoSlice::advance_slices(&mut pending, n),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        slices.clear();
    }
    Ok(())
}

fn receive(socket: &mut UnixStream, out: &mut impl Write, fail_on_error: bool) -> io::Result<()> {
    let mut length = [0; 8];
    socket.read_exact(&mut length)?;
    let size = u64::from_be_bytes(length);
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
    let mut socket = UnixStream::connect(root.join("primary.sock"))?;
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        writeln!(socket, "{line}")?;
        receive(&mut socket, &mut out, false)?;
    }
    Ok(())
}

/// The opt-in client sends one complete, bounded request and exits nonzero
/// on a SQL error. A lost acknowledgement must be reconciled before retry.
pub fn connect_batch(root: &Path, workers: usize) -> io::Result<()> {
    let mut body = String::new();
    let size = io::stdin()
        .lock()
        .take(MAX_REQUEST + 1)
        .read_to_string(&mut body)?;
    if size as u64 > MAX_REQUEST {
        return Err(io::Error::other("oversized batch"));
    }
    let mut socket = UnixStream::connect(root.join("primary.sock"))?;
    writeln!(socket, "@batch {workers} {size}")?;
    socket.write_all(body.as_bytes())?;
    receive(&mut socket, &mut io::stdout().lock(), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_truncated_oversized_and_extra_fields_before_execution() {
        for header in ["2 8", "1 999999999", "2 1 more", "1", "bad 2"] {
            assert!(read_batch(header, &mut &b"abc"[..]).is_err());
        }
        let mut input = &b"abcNEXT"[..];
        assert_eq!(read_batch("3 3", &mut input).unwrap(), (3, "abc".into()));
        assert_eq!(input, b"NEXT");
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
