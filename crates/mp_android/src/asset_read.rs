use std::io::{self, Read};

const MAX_APK_ASSET_BYTES: usize = 64 * 1024 * 1024;

pub(crate) fn read_asset(reader: impl Read, length: usize) -> io::Result<Vec<u8>> {
    if length > MAX_APK_ASSET_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "APK asset exceeds 64 MiB",
        ));
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(length)
        .map_err(|_| io::Error::from(io::ErrorKind::OutOfMemory))?;
    bytes.resize(length, 0);
    let mut reader = reader.take(length as u64 + 1);
    reader.read_exact(&mut bytes)?;
    match reader.read_exact(&mut [0]) {
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(bytes),
        Err(error) => Err(error),
        Ok(()) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "APK asset exceeds declared length",
        )),
    }
}

#[cfg(test)]
mod tests;
