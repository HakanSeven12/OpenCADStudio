//! Random-access byte sources.
//!
//! The decoder never needs the whole file: it reads the header, the parts of
//! the block index it needs, and the blocks a request touches, through
//! [`Source::read_at`].

use std::io::{Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex};

use crate::error::{Error, Result};

/// A random-access, read-only byte source.
///
/// Implementations must be safe to share between threads; `read_at` takes
/// `&self`. Provided: in-memory bytes (`Vec<u8>`, `Box<[u8]>`, `Arc<[u8]>`,
/// `&'static [u8]`, or any `AsRef<[u8]>` through [`BytesSource`], which also
/// covers a memory map owned by the caller) and any `Read + Seek` through
/// [`ReaderSource`].
pub trait Source: Send + Sync {
    /// Total length in bytes.
    fn len(&self) -> u64;
    /// Whether the source is empty.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Fills `buf` with the bytes at `offset..offset + buf.len()`. Reading
    /// past the end is an error.
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()>;
}

fn slice_read(data: &[u8], offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
    let s = usize::try_from(offset)
        .ok()
        .and_then(|s| Some(s..s.checked_add(buf.len())?))
        .and_then(|r| data.get(r))
        .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::UnexpectedEof))?;
    buf.copy_from_slice(s);
    Ok(())
}

impl Source for Vec<u8> {
    fn len(&self) -> u64 {
        self.as_slice().len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        slice_read(self, offset, buf)
    }
}

impl Source for Box<[u8]> {
    fn len(&self) -> u64 {
        self.as_ref().len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        slice_read(self, offset, buf)
    }
}

impl Source for Arc<[u8]> {
    fn len(&self) -> u64 {
        self.as_ref().len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        slice_read(self, offset, buf)
    }
}

impl Source for &'static [u8] {
    fn len(&self) -> u64 {
        <[u8]>::len(self) as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        slice_read(self, offset, buf)
    }
}

/// Any `AsRef<[u8]>` (for example a memory map created by the caller) as a
/// [`Source`].
#[derive(Debug, Clone)]
pub struct BytesSource<T>(pub T);

impl<T: AsRef<[u8]> + Send + Sync> Source for BytesSource<T> {
    fn len(&self) -> u64 {
        self.0.as_ref().len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        slice_read(self.0.as_ref(), offset, buf)
    }
}

/// A shared source is a source (lets the caller keep a handle, e.g. to
/// count the bytes read).
impl<S: Source + ?Sized> Source for Arc<S> {
    fn len(&self) -> u64 {
        (**self).len()
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        (**self).read_at(offset, buf)
    }
}

/// Any `Read + Seek` (a `File`, a cursor…) as a [`Source`]. Reads are
/// serialised by a mutex; open several readers if you need parallel I/O.
#[derive(Debug)]
pub struct ReaderSource<R> {
    inner: Mutex<R>,
    len: u64,
}

impl<R: Read + Seek> ReaderSource<R> {
    /// Wraps a reader; its length is found by seeking to the end.
    pub fn new(mut r: R) -> std::io::Result<Self> {
        let len = r.seek(SeekFrom::End(0))?;
        Ok(ReaderSource {
            inner: Mutex::new(r),
            len,
        })
    }
}

impl<R: Read + Seek + Send> Source for ReaderSource<R> {
    fn len(&self) -> u64 {
        self.len
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        if offset
            .checked_add(buf.len() as u64)
            .is_none_or(|e| e > self.len)
        {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        // A poisoned lock only means another reader panicked mid-read; the
        // next read seeks anyway, so the state is still usable.
        let mut r = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        r.seek(SeekFrom::Start(offset))?;
        r.read_exact(buf)
    }
}

/// Reads `len` bytes at `offset`, checking the bounds of the source and the
/// allocation limit first.
pub(crate) fn read_vec(
    src: &dyn Source,
    offset: u64,
    len: u64,
    max_alloc: u64,
    what: &'static str,
) -> Result<Vec<u8>> {
    if offset.checked_add(len).is_none_or(|e| e > src.len()) {
        return Err(Error::Truncated(what));
    }
    if len > max_alloc {
        return Err(Error::LimitExceeded(format!(
            "{what}: {len} bytes exceed max_alloc_bytes = {max_alloc}"
        )));
    }
    let n = usize::try_from(len).map_err(|_| Error::OutOfMemory)?;
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| Error::OutOfMemory)?;
    v.resize(n, 0);
    src.read_at(offset, &mut v)?;
    Ok(v)
}
