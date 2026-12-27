//! One descriptor, only during the initial handshake. Linux closes any
//! surplus descriptors that do not fit the recvmsg control buffer.
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::net::UnixStream;

const MARKER: u8 = b'M';
const FD_BYTES: u32 = size_of::<RawFd>() as u32;
// SAFETY: these libc helpers do only layout arithmetic for a single int.
const SPACE: usize = unsafe { libc::CMSG_SPACE(FD_BYTES) as usize };
const LENGTH: usize = unsafe { libc::CMSG_LEN(FD_BYTES) as usize };

#[repr(C)]
union Control {
    _alignment: std::mem::ManuallyDrop<libc::cmsghdr>,
    bytes: [u8; SPACE],
}

fn message(byte: &mut u8, vector: &mut libc::iovec, control: &mut Control) -> libc::msghdr {
    vector.iov_base = std::ptr::from_mut(byte).cast();
    vector.iov_len = 1;
    // SAFETY: null pointer and zero length are valid for unused msghdr fields.
    let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
    msg.msg_iov = vector;
    msg.msg_iovlen = 1;
    msg.msg_control = std::ptr::from_mut(control).cast();
    msg.msg_controllen = SPACE;
    msg
}

pub(super) fn send(socket: &UnixStream, file: &File) -> io::Result<()> {
    let mut byte = MARKER;
    let mut vector = libc::iovec {
        iov_base: std::ptr::null_mut(),
        iov_len: 0,
    };
    let mut control = Control { bytes: [0; SPACE] };
    let msg = message(&mut byte, &mut vector, &mut control);
    // SAFETY: control is aligned for cmsghdr with space for one descriptor.
    // The payload, vector, file and control remain live during sendmsg.
    let sent = unsafe {
        let hdr = libc::CMSG_FIRSTHDR(&msg);
        (*hdr).cmsg_level = libc::SOL_SOCKET;
        (*hdr).cmsg_type = libc::SCM_RIGHTS;
        (*hdr).cmsg_len = LENGTH;
        libc::CMSG_DATA(hdr)
            .cast::<RawFd>()
            .write_unaligned(file.as_raw_fd());
        libc::sendmsg(socket.as_raw_fd(), &msg, libc::MSG_NOSIGNAL)
    };
    match sent {
        1 => Ok(()),
        -1 => Err(io::Error::last_os_error()),
        _ => Err(io::ErrorKind::WriteZero.into()),
    }
}

pub(super) fn receive(socket: &UnixStream) -> io::Result<File> {
    let mut byte = 0;
    let mut vector = libc::iovec {
        iov_base: std::ptr::null_mut(),
        iov_len: 0,
    };
    let mut control = Control { bytes: [0; SPACE] };
    let mut msg = message(&mut byte, &mut vector, &mut control);
    // Do not let alignment padding accept a second fd.
    msg.msg_controllen = LENGTH;
    let invalid = || io::Error::other("shared replies unavailable or invalid descriptor");
    // SAFETY: recvmsg writes at most one byte and LENGTH control bytes.
    // Take ownership of any delivered fd even on a truncated or bad marker.
    let file = unsafe {
        if libc::recvmsg(socket.as_raw_fd(), &mut msg, libc::MSG_CMSG_CLOEXEC) < 0 {
            return Err(io::Error::last_os_error());
        }
        let hdr = libc::CMSG_FIRSTHDR(&msg);
        if hdr.is_null()
            || (*hdr).cmsg_level != libc::SOL_SOCKET
            || (*hdr).cmsg_type != libc::SCM_RIGHTS
            || (*hdr).cmsg_len != LENGTH
        {
            return Err(invalid());
        }
        File::from_raw_fd(libc::CMSG_DATA(hdr).cast::<RawFd>().read_unaligned())
    };
    if byte != MARKER || msg.msg_flags & libc::MSG_CTRUNC != 0 {
        return Err(invalid());
    }
    Ok(file)
}
