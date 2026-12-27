use super::*;

fn read_asset(reader: impl Read, length: usize) -> io::Result<Vec<u8>> {
    read_asset_limited(reader, length, MAX_APK_ASSET_BYTES)
}

#[test]
fn exact_limit_and_oversize_before_io() {
    let n = MAX_APK_ASSET_BYTES;
    assert_eq!(
        read_asset(io::repeat(7).take(n as u64), n).unwrap().len(),
        n
    );
    struct Unread;
    impl Read for Unread {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            panic!("oversized asset read")
        }
    }
    assert_eq!(
        read_asset(Unread, n + 1).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn validates_declared_asset_length() {
    assert_eq!(read_asset(&b""[..], 0).unwrap(), b"");
    assert_eq!(read_asset(&b"abc"[..], 3).unwrap(), b"abc");
    assert_eq!(
        read_asset(&b"abc"[..], 4).unwrap_err().kind(),
        io::ErrorKind::UnexpectedEof
    );
    assert_eq!(
        read_asset(&b"abc"[..], 2).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(
        read_asset(io::empty(), usize::MAX).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn read_asset_limited_rejects_oversize_before_io() {
    struct Unread;
    impl Read for Unread {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            panic!("should not read past caller cap")
        }
    }
    assert_eq!(read_asset_limited(&b"abc"[..], 3, 3).unwrap(), b"abc");
    assert_eq!(
        read_asset_limited(Unread, 4, 3).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}
