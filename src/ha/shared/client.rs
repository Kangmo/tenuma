//! A single outstanding request keeps the server's reply slot leased
//! until the application finishes its callback.
use super::{wire, Slot, MAPPED, REQUEST};
use crate::ha::MAX_REQUEST;
use std::io::{self, IoSlice, Read};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

#[cfg(test)]
mod tests;

/// Raw wire bytes, without the trailing newline added by the CLI.
/// SQL errors are inline replies beginning with ORA-.
#[derive(Clone, Copy)]
pub enum SharedReply<'a> {
    /// Borrowed from the client's reusable socket buffer.
    Inline(&'a [u8]),
    /// Borrowed directly from the server's read-only reply mapping.
    Mapped(&'a [u8]),
}

impl<'a> SharedReply<'a> {
    pub fn bytes(self) -> &'a [u8] {
        match self {
            Self::Inline(bytes) | Self::Mapped(bytes) => bytes,
        }
    }
}

/// An opt-in local session. An I/O failure or a panicking consumer
/// disconnects it. Reconcile any pending writes before reconnecting.
pub struct SharedClient {
    socket: Option<UnixStream>,
    slot: Slot,
    inline: Vec<u8>,
    limit: usize,
}

impl SharedClient {
    /// Negotiate shared replies before sending SQL. The inline byte
    /// limit applies to socket payloads, including errors and results
    /// larger than the slot. A reply exceeding it closes the session.
    ///
    /// # Safety
    ///
    /// Use only a private directory and a trusted service. Every writer
    /// of the mapping must leave published bytes unchanged until this
    /// client acknowledges them, including on timeout or disconnection.
    /// Sealing prevents new writers but cannot constrain the original one.
    pub unsafe fn connect(root: &Path, limit: usize, timeout: Duration) -> io::Result<Self> {
        let mut socket = UnixStream::connect(root.join("primary.sock"))?;
        socket.set_read_timeout(Some(timeout))?;
        socket.set_write_timeout(Some(timeout))?;
        let slot = Slot::request(&mut socket)?;
        Ok(Self {
            socket: Some(socket),
            slot,
            inline: Vec::new(),
            limit,
        })
    }

    /// Send one SQL line without the newline. Only owned results can
    /// escape the callback when they depend on the reply.
    ///
    /// ```compile_fail
    /// # use oracle_rust::ha::SharedClient;
    /// fn escape(client: &mut SharedClient) -> &[u8] {
    ///     client.query("status", |reply| reply.bytes()).unwrap()
    /// }
    /// ```
    pub fn query<T>(
        &mut self,
        sql: &str,
        consume: impl FnOnce(SharedReply<'_>) -> T,
    ) -> io::Result<T> {
        if sql.len() as u64 >= MAX_REQUEST
            || sql.contains('\n')
            || sql.starts_with("@batch ")
            || sql.trim() == REQUEST.trim_end()
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected one SQL line",
            ));
        }
        self.exchange(
            |socket| {
                wire::write_slices(
                    socket,
                    &mut [IoSlice::new(sql.as_bytes()), IoSlice::new(b"\n")],
                )
            },
            consume,
        )
    }

    /// Execute a newline-delimited SQL batch as a single request.
    pub fn batch<T>(
        &mut self,
        workers: usize,
        sql: &str,
        consume: impl FnOnce(SharedReply<'_>) -> T,
    ) -> io::Result<T> {
        if sql.len() as u64 > MAX_REQUEST {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "oversized batch",
            ));
        }
        self.exchange(
            |socket| wire::write_batch_request(socket, workers, sql),
            consume,
        )
    }

    fn exchange<T>(
        &mut self,
        send: impl FnOnce(&mut UnixStream) -> io::Result<()>,
        consume: impl FnOnce(SharedReply<'_>) -> T,
    ) -> io::Result<T> {
        // Take ownership so any early return or unwind drops the socket.
        let mut socket = self.socket.take().ok_or(io::ErrorKind::NotConnected)?;
        send(&mut socket)?;
        let header = wire::read_length(&mut socket)?;
        let result = if header & MAPPED != 0 {
            let length = self.slot.checked_size(header & !MAPPED)?;
            // SAFETY: sealed, live, bounded mapping. The trusted publisher
            // holds these bytes stable. The callback's result cannot borrow
            // them, and the server only reuses them after our ACK.
            let bytes = unsafe { std::slice::from_raw_parts(self.slot.address, length) };
            let result = consume(SharedReply::Mapped(bytes));
            Slot::acknowledge(&mut socket)?;
            result
        } else {
            if header > self.limit as u64 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "inline reply too large",
                ));
            }
            let length = header as usize;
            if length > self.inline.len() {
                self.inline
                    .try_reserve_exact(length - self.inline.len())
                    .map_err(io::Error::other)?;
                self.inline.resize(length, 0);
            }
            let bytes = &mut self.inline[..length];
            socket.read_exact(bytes)?;
            consume(SharedReply::Inline(bytes))
        };
        self.socket = Some(socket);
        Ok(result)
    }
}
