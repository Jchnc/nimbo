//! MD5 helpers: an incremental hasher that can follow a seekable file, and
//! whole-file hashing.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use md5::{Digest, Md5};

const READ_BUFFER: usize = 1024 * 1024;

/// Lowercase hex encoding of a digest.
pub(crate) fn to_hex(digest: &[u8]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Hex MD5 of `data`.
pub(crate) fn hex_of(data: &[u8]) -> String {
    to_hex(&Md5::digest(data))
}

/// Streams the file at `path` through MD5. Blocking.
pub(crate) fn hash_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Md5::new();
    feed(&mut hasher, &mut file, u64::MAX)?;
    Ok(to_hex(&hasher.finalize()))
}

/// MD5 of the prefix of a file hashed so far.
///
/// Uploads read chunks in order, but a resumed or rewound session may ask for
/// an earlier or later offset. [`align`](Self::align) brings the hasher to the
/// requested offset by hashing the gap from disk, or starting over when it has
/// already hashed past it.
#[derive(Debug)]
pub(crate) struct PrefixMd5 {
    hasher: Md5,
    position: u64,
}

impl PrefixMd5 {
    pub fn new() -> Self {
        Self {
            hasher: Md5::new(),
            position: 0,
        }
    }

    /// Makes the hasher cover exactly `file[..offset]`. Blocking.
    pub fn align(&mut self, file: &mut File, offset: u64) -> io::Result<()> {
        if self.position > offset {
            *self = Self::new();
        }
        if self.position < offset {
            file.seek(SeekFrom::Start(self.position))?;
            let gap = offset - self.position;
            self.position += feed(&mut self.hasher, file, gap)?;
            if self.position != offset {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
        }
        Ok(())
    }

    /// Hashes `data`, which must start at the current position.
    pub fn update(&mut self, data: &[u8]) {
        self.hasher.update(data);
        self.position += data.len() as u64;
    }

    /// Hex digest of everything hashed so far.
    pub fn hex(&self) -> String {
        to_hex(&self.hasher.clone().finalize())
    }
}

/// Feeds up to `limit` bytes from `reader` into `hasher`; returns the count.
fn feed(hasher: &mut Md5, reader: &mut impl Read, limit: u64) -> io::Result<u64> {
    let mut buffer = vec![0u8; READ_BUFFER];
    let mut fed = 0u64;
    while fed < limit {
        let want = usize::try_from(limit - fed).map_or(READ_BUFFER, |rest| rest.min(READ_BUFFER));
        let read = reader.read(&mut buffer[..want])?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        fed += read as u64;
    }
    Ok(fed)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    #[test]
    fn hex_of_known_value() {
        assert_eq!(hex_of(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
    }

    #[test]
    fn align_handles_forward_gaps_and_rewinds() {
        let mut temp = tempfile::tempfile().unwrap();
        temp.write_all(b"hello world").unwrap();
        let mut md5 = PrefixMd5::new();

        md5.align(&mut temp, 6).unwrap();
        assert_eq!(md5.hex(), hex_of(b"hello "));

        md5.update(b"world");
        assert_eq!(md5.hex(), hex_of(b"hello world"));

        md5.align(&mut temp, 5).unwrap();
        assert_eq!(md5.hex(), hex_of(b"hello"));
    }

    #[test]
    fn align_past_the_end_fails() {
        let mut temp = tempfile::tempfile().unwrap();
        temp.write_all(b"abc").unwrap();
        let mut md5 = PrefixMd5::new();
        assert!(md5.align(&mut temp, 10).is_err());
    }
}
