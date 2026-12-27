use super::*;
use std::os::fd::AsRawFd;

#[test]
fn slot_boundaries_permissions_and_reuse() {
    let (a, b) = UnixStream::pair().unwrap();
    let mut writer = Slot::offer(&a, MIN_BYTES).unwrap();
    let fd = rights::receive(&b).unwrap();
    assert_ne!(
        unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFD) } & libc::FD_CLOEXEC,
        0
    );
    use std::os::unix::fs::FileExt;
    assert!(fd.write_at(b"x", 0).is_err());
    assert!(fd.set_len(0).is_err());
    assert!(fd.set_len((MIN_BYTES + 1) as u64).is_err());
    assert!(Slot::map(&fd, MIN_BYTES, true).is_err());
    let reader = Slot::reader(fd).unwrap();
    for n in [MIN_BYTES - 1, MIN_BYTES, MIN_BYTES + 1] {
        let text = "é".repeat((n - 2) / 2);
        let suffix = "x".repeat(n - 1 - text.len());
        let result = writer.store(&[&text, &suffix]);
        if n == MIN_BYTES {
            assert_eq!(result, Some(MAPPED | n as u64));
            let target = anonymous().unwrap();
            reader.output(n as u64, target.as_raw_fd()).unwrap();
            let mut data = vec![0; n];
            target.read_exact_at(&mut data, 0).unwrap();
            assert_eq!(data, format!("{text}\n{suffix}").as_bytes());
        } else {
            assert!(result.is_none());
        }
    }
    assert!(reader.output(u64::MAX, -1).is_err());
    assert!(reader.output(0, -1).is_err());
    assert!(writer.store(&[]).is_none());
    assert!(writer.store(&[&"a".repeat(MIN_BYTES)]).is_some());
}

#[test]
fn reject_unsealed_wrong_size_and_missing_rights() {
    let (mut a, b) = UnixStream::pair().unwrap();
    a.write_all(b"M").unwrap();
    assert!(rights::receive(&b).is_err());
    let file = anonymous().unwrap();
    file.set_len(MIN_BYTES as u64).unwrap();
    rights::send(&a, &file).unwrap();
    assert!(Slot::reader(rights::receive(&b).unwrap()).is_err());
    file.set_len(1).unwrap();
    seal(&file).unwrap();
    assert!(Slot::reader(file).is_err());
    assert!(validate_size(1).is_err());
    assert!(validate_size(MAX_BYTES + 1).is_err());
    assert_eq!(validate_size(MAX_BYTES).unwrap(), MAX_BYTES);
}
