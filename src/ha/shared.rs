//! Linux per-connection reply slot. Never expose table pages, speculative
//! execution, or the worker pool. Only the server has a writable mapping.
mod client;
pub use client::{SharedClient, SharedReply};
mod rights;
#[cfg(test)]
mod tests;

use super::{io, wire, File, Read, UnixStream, Write};
use std::os::fd::{AsRawFd, FromRawFd, RawFd};

pub(super) const REQUEST: &str = "@shm 1\n";
pub(super) const MAPPED: u64 = 1 << 63;
const ACK: u8 = 6;
const MIN_BYTES: usize = 64 * 1024;
const MAX_BYTES: usize = 16 * 1024 * 1024;
const SEALS: i32 =
    libc::F_SEAL_GROW | libc::F_SEAL_SHRINK | libc::F_SEAL_FUTURE_WRITE | libc::F_SEAL_SEAL;

pub(super) fn validate_size(size: usize) -> io::Result<usize> {
    if !(MIN_BYTES..=MAX_BYTES).contains(&size) {
        return Err(io::Error::other(
            "ORACLE_SHARED_REPLY_BYTES must be zero or 65536..16777216",
        ));
    }
    Ok(size)
}

fn anonymous() -> io::Result<File> {
    // SAFETY: the name is NUL terminated. On success we own the new fd.
    unsafe {
        let fd = libc::memfd_create(
            c"oracle-reply".as_ptr(),
            libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING,
        );
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(File::from_raw_fd(fd))
    }
}

fn seal(file: &File) -> io::Result<()> {
    // SAFETY: a live file descriptor and integer flags, no pointer argument.
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_ADD_SEALS, SEALS) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(super) struct Slot {
    address: *mut u8,
    size: usize,
    writable: bool,
}

impl Slot {
    fn map(file: &File, size: usize, writable: bool) -> io::Result<Self> {
        let prot = if writable {
            libc::PROT_WRITE | libc::PROT_READ
        } else {
            libc::PROT_READ
        };
        // SAFETY: caller has allocated or checked the entire size. Drop
        // releases the mapping independently of the descriptor lifetime.
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                size,
                prot,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let slot = Self {
            address: ptr.cast(),
            size,
            writable,
        };
        if ptr.is_null() {
            return Err(io::Error::other("null shared mapping"));
        }
        Ok(slot)
    }

    pub(super) fn offer(socket: &UnixStream, size: usize) -> io::Result<Self> {
        let size = validate_size(size)?;
        let file = anonymous()?;
        // Reserve backing pages before making the slot visible.
        // SAFETY: length is bounded above, offset is zero and fd is live.
        let error = unsafe { libc::posix_fallocate(file.as_raw_fd(), 0, size as libc::off_t) };
        if error != 0 {
            return Err(io::Error::from_raw_os_error(error));
        }
        let slot = Self::map(&file, size, true)?;
        seal(&file)?;
        rights::send(socket, &file)?;
        Ok(slot)
    }

    fn reader(file: File) -> io::Result<Self> {
        // SAFETY: F_GET_SEALS takes no additional arguments. Check before
        // fstat so that the peer cannot shrink the validated mapping.
        let seals = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GET_SEALS) };
        if seals < 0 || seals & SEALS != SEALS {
            return Err(io::Error::other("invalid reply seals"));
        }
        let size =
            validate_size(usize::try_from(file.metadata()?.len()).map_err(io::Error::other)?)?;
        Self::map(&file, size, false)
    }

    pub(super) fn request(socket: &mut UnixStream) -> io::Result<Self> {
        socket.write_all(REQUEST.as_bytes())?;
        Self::reader(rights::receive(socket)?)
    }

    fn store(&mut self, rows: &[&str]) -> Option<u64> {
        // The shared helper saturates on overflow, outside the slot limit.
        let length = wire::batch_len(rows);
        if !self.writable || !(MIN_BYTES..=self.size).contains(&length) {
            return None;
        }
        let mut used = 0;
        for (i, row) in rows.iter().enumerate() {
            // SAFETY: batch_len includes every separator. Source strings
            // are private process storage and never alias this mapping.
            unsafe {
                if i != 0 {
                    self.address.add(used).write(b'\n');
                    used += 1;
                }
                std::ptr::copy_nonoverlapping(row.as_ptr(), self.address.add(used), row.len());
            }
            used += row.len();
        }
        Some(MAPPED | length as u64)
    }

    pub(super) fn send(
        &mut self,
        input: &mut io::BufReader<&mut UnixStream>,
        rows: &[&str],
    ) -> io::Result<bool> {
        let Some(length) = self.store(rows) else {
            return Ok(false);
        };
        input.get_mut().write_all(&length.to_be_bytes())?;
        let mut ack = [0];
        input.read_exact(&mut ack)?;
        if ack[0] != ACK {
            return Err(io::Error::other("missing shared reply acknowledgement"));
        }
        Ok(true)
    }

    fn checked_size(&self, bytes: u64) -> io::Result<usize> {
        if !(MIN_BYTES as u64..=self.size as u64).contains(&bytes) {
            return Err(io::Error::other("invalid shared reply size"));
        }
        Ok(bytes as usize)
    }

    fn output(&self, bytes: u64, fd: RawFd) -> io::Result<()> {
        let bytes = self.checked_size(bytes)?;
        let mut offset = 0;
        while offset < bytes {
            // SAFETY: the size is sealed and the range is inside the live
            // mapping. Let write(2) read it without forming a Rust reference
            // to bytes an external process could change.
            let n = unsafe { libc::write(fd, self.address.add(offset).cast(), bytes - offset) };
            if n < 0 {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(error);
            }
            if n == 0 {
                return Err(io::ErrorKind::WriteZero.into());
            }
            offset += n as usize;
        }
        Ok(())
    }

    pub(super) fn receive(
        &self,
        socket: &mut UnixStream,
        bytes: u64,
        out: &mut io::StdoutLock<'_>,
    ) -> io::Result<()> {
        out.flush()?;
        self.output(bytes, out.as_raw_fd())?;
        writeln!(out)?;
        out.flush()?;
        Self::acknowledge(socket)
    }

    fn acknowledge(socket: &mut UnixStream) -> io::Result<()> {
        socket.write_all(&[ACK])
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        // SAFETY: each successful map has exactly one owner.
        unsafe {
            libc::munmap(self.address.cast(), self.size);
        }
    }
}
