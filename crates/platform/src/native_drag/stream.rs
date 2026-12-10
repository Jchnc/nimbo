//! The `IStream` a drop target reads one dragged file from.

use std::ffi::c_void;
use std::io::{self, SeekFrom};
use std::sync::Mutex;

use windows::Win32::Foundation::{
    E_FAIL, E_NOTIMPL, E_POINTER, S_FALSE, S_OK, STG_E_ACCESSDENIED, STG_E_INVALIDFUNCTION,
    STG_E_READFAULT,
};
use windows::Win32::System::Com::{
    ISequentialStream_Impl, IStream, IStream_Impl, LOCKTYPE, STATFLAG, STATSTG, STGC, STGTY_STREAM,
    STREAM_SEEK, STREAM_SEEK_CUR, STREAM_SEEK_END, STREAM_SEEK_SET,
};
use windows::core::{HRESULT, Ref, implement};

use super::ContentReader;

/// Opens the file when the target first touches the stream, so handing the
/// stream out never waits for the network.
type Opener = Box<dyn FnOnce() -> io::Result<Box<dyn ContentReader>> + Send>;

enum Source {
    Pending(Opener),
    Open(Box<dyn ContentReader>),
    /// Opening failed; every call fails the same way.
    Failed(io::ErrorKind),
}

impl Source {
    fn reader(&mut self) -> io::Result<&mut dyn ContentReader> {
        if matches!(self, Self::Pending(_)) {
            let Self::Pending(open) = std::mem::replace(self, Self::Failed(io::ErrorKind::Other))
            else {
                return Err(io::Error::other("the file was not opened"));
            };
            *self = match open() {
                Ok(reader) => Self::Open(reader),
                Err(error) => Self::Failed(error.kind()),
            };
        }
        match self {
            Self::Open(reader) => Ok(reader.as_mut()),
            Self::Failed(kind) => Err(io::Error::from(*kind)),
            Self::Pending(_) => Err(io::Error::other("the file was not opened")),
        }
    }
}

/// A read-only, seekable view of one remote file.
#[implement(IStream)]
pub(super) struct DragStream {
    source: Mutex<Source>,
}

impl DragStream {
    pub(super) fn new(open: Opener) -> Self {
        Self {
            source: Mutex::new(Source::Pending(open)),
        }
    }

    fn with<T>(&self, f: impl FnOnce(&mut dyn ContentReader) -> io::Result<T>) -> io::Result<T> {
        let mut source = self
            .source
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        f(source.reader()?)
    }
}

fn failure(code: HRESULT) -> windows::core::Error {
    windows::core::Error::from(code)
}

#[allow(non_snake_case)]
impl ISequentialStream_Impl for DragStream_Impl {
    fn Read(&self, pv: *mut c_void, cb: u32, pcbread: *mut u32) -> HRESULT {
        if pv.is_null() {
            return E_POINTER;
        }
        // SAFETY: the caller promises `pv` points to `cb` writable bytes.
        let buffer = unsafe { std::slice::from_raw_parts_mut(pv.cast::<u8>(), cb as usize) };
        let mut filled = 0;
        let outcome = self.with(|reader| {
            // A short read is not the end of the file; keep going until the
            // buffer is full or the file ends.
            while filled < buffer.len() {
                match reader.read(&mut buffer[filled..])? {
                    0 => break,
                    read => filled += read,
                }
            }
            Ok(())
        });
        if !pcbread.is_null() {
            // SAFETY: a non-null `pcbread` points to a writable `u32`.
            unsafe { pcbread.write(filled as u32) };
        }
        match outcome {
            // Bytes already delivered are not lost to a later failure; the
            // error resurfaces on the next call.
            Err(_) if filled == 0 => STG_E_READFAULT,
            _ if filled < cb as usize => S_FALSE,
            _ => S_OK,
        }
    }

    fn Write(&self, _pv: *const c_void, _cb: u32, _pcbwritten: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}

#[allow(non_snake_case)]
impl IStream_Impl for DragStream_Impl {
    fn Seek(
        &self,
        dlibmove: i64,
        dworigin: STREAM_SEEK,
        plibnewposition: *mut u64,
    ) -> windows::core::Result<()> {
        let from = match dworigin {
            STREAM_SEEK_SET => SeekFrom::Start(
                u64::try_from(dlibmove).map_err(|_| failure(STG_E_INVALIDFUNCTION))?,
            ),
            STREAM_SEEK_CUR => SeekFrom::Current(dlibmove),
            STREAM_SEEK_END => SeekFrom::End(dlibmove),
            _ => return Err(failure(STG_E_INVALIDFUNCTION)),
        };
        let position = self
            .with(|reader| reader.seek(from))
            .map_err(|_| failure(STG_E_INVALIDFUNCTION))?;
        if !plibnewposition.is_null() {
            // SAFETY: a non-null `plibnewposition` points to a writable `u64`.
            unsafe { plibnewposition.write(position) };
        }
        Ok(())
    }

    fn SetSize(&self, _libnewsize: u64) -> windows::core::Result<()> {
        Err(failure(STG_E_ACCESSDENIED))
    }

    fn CopyTo(
        &self,
        pstm: Ref<IStream>,
        cb: u64,
        pcbread: *mut u64,
        pcbwritten: *mut u64,
    ) -> windows::core::Result<()> {
        const CHUNK: usize = 256 * 1024;
        let target = pstm.ok()?;
        let mut buffer = vec![0u8; CHUNK];
        let (mut read_total, mut written_total) = (0u64, 0u64);
        let result = self.with(|reader| {
            while read_total < cb {
                let wanted = usize::try_from(cb - read_total).map_or(CHUNK, |left| left.min(CHUNK));
                let read = reader.read(&mut buffer[..wanted])?;
                if read == 0 {
                    break;
                }
                read_total += read as u64;
                let mut written = 0u32;
                // SAFETY: `buffer` holds `read` initialised bytes and
                // `written` is a valid out pointer for the call.
                let status = unsafe {
                    target.Write(buffer.as_ptr().cast(), read as u32, Some(&mut written))
                };
                written_total += u64::from(written);
                if status.is_err() || (written as usize) < read {
                    return Err(io::Error::other("the destination stream refused data"));
                }
            }
            Ok(())
        });
        // SAFETY: non-null out pointers refer to writable `u64`s.
        unsafe {
            if !pcbread.is_null() {
                pcbread.write(read_total);
            }
            if !pcbwritten.is_null() {
                pcbwritten.write(written_total);
            }
        }
        result.map_err(|_| failure(STG_E_READFAULT))
    }

    fn Commit(&self, _grfcommitflags: &STGC) -> windows::core::Result<()> {
        Ok(())
    }

    fn Revert(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn LockRegion(
        &self,
        _liboffset: u64,
        _cb: u64,
        _dwlocktype: &LOCKTYPE,
    ) -> windows::core::Result<()> {
        Err(failure(STG_E_INVALIDFUNCTION))
    }

    fn UnlockRegion(
        &self,
        _liboffset: u64,
        _cb: u64,
        _dwlocktype: u32,
    ) -> windows::core::Result<()> {
        Err(failure(STG_E_INVALIDFUNCTION))
    }

    fn Stat(&self, pstatstg: *mut STATSTG, _grfstatflag: &STATFLAG) -> windows::core::Result<()> {
        if pstatstg.is_null() {
            return Err(failure(E_POINTER));
        }
        let size = self
            .with(|reader| reader.size())
            .map_err(|_| failure(E_FAIL))?;
        // SAFETY: `pstatstg` is non-null and points to a writable `STATSTG`;
        // an all-zero value is valid (null name, zero times).
        unsafe {
            let mut stat: STATSTG = std::mem::zeroed();
            stat.r#type = STGTY_STREAM.0 as u32;
            stat.cbSize = size;
            pstatstg.write(stat);
        }
        Ok(())
    }

    fn Clone(&self) -> windows::core::Result<IStream> {
        Err(failure(E_NOTIMPL))
    }
}
