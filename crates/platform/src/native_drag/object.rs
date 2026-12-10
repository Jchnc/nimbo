//! The data object a drop target queries: the file list and, per file, a
//! stream with its content.

use std::mem::ManuallyDrop;
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{
    DATA_S_SAMEFORMATETC, DV_E_DVASPECT, DV_E_FORMATETC, DV_E_LINDEX, DV_E_TYMED, E_FAIL,
    E_NOTIMPL, E_OUTOFMEMORY, HGLOBAL, OLE_E_ADVISENOTSUPPORTED, S_OK,
};
use windows::Win32::System::Com::{
    DVASPECT_CONTENT, FORMATETC, IAdviseSink, IDataObject, IDataObject_Impl, IEnumFORMATETC,
    IEnumSTATDATA, IStream, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL, TYMED_ISTREAM,
};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::DROPEFFECT_COPY;
use windows::Win32::UI::Shell::{
    CFSTR_FILECONTENTS, CFSTR_FILEDESCRIPTORW, CFSTR_PREFERREDDROPEFFECT, SHCreateStdEnumFmtEtc,
};
use windows::core::{BOOL, HRESULT, Ref, implement};

use super::descriptor::group_descriptor;
use super::stream::DragStream;
use super::{DragItem, DragProvider, ItemKind};

/// `IDataObject::EnumFormatEtc` direction for formats that can be read.
const DATADIR_GET: u32 = 1;

/// Registered clipboard formats of the shell's virtual-file protocol.
#[derive(Clone, Copy)]
struct Formats {
    descriptor: u16,
    contents: u16,
    effect: u16,
}

impl Formats {
    fn register() -> Self {
        let register = |name| {
            // SAFETY: `name` is a valid, null-terminated wide string constant.
            // Clipboard format ids are 0xC000..=0xFFFF, so they fit a `u16`.
            unsafe { RegisterClipboardFormatW(name) as u16 }
        };
        Self {
            descriptor: register(CFSTR_FILEDESCRIPTORW),
            contents: register(CFSTR_FILECONTENTS),
            effect: register(CFSTR_PREFERREDDROPEFFECT),
        }
    }

    fn format(cf_format: u16, tymed: i32) -> FORMATETC {
        FORMATETC {
            cfFormat: cf_format,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: tymed as u32,
        }
    }
}

/// The dragged files, as the drop target sees them.
#[implement(IDataObject)]
pub(super) struct DragData {
    provider: Arc<dyn DragProvider>,
    formats: Formats,
    items: Mutex<Option<Arc<Vec<DragItem>>>>,
}

impl DragData {
    pub(super) fn new(provider: Arc<dyn DragProvider>) -> Self {
        Self {
            provider,
            formats: Formats::register(),
            items: Mutex::new(None),
        }
    }

    /// The file list, asked of the provider the first time it is needed.
    fn items(&self) -> windows::core::Result<Arc<Vec<DragItem>>> {
        let mut cached = self
            .items
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(items) = cached.as_ref() {
            return Ok(Arc::clone(items));
        }
        let items = Arc::new(
            self.provider
                .items()
                .map_err(|error| windows::core::Error::new(E_FAIL, error.to_string()))?,
        );
        *cached = Some(Arc::clone(&items));
        Ok(items)
    }
}

/// Copies `bytes` into a movable global block the receiver then owns.
fn global_block(bytes: &[u8]) -> windows::core::Result<HGLOBAL> {
    // SAFETY: the block is allocated with room for `bytes`, locked only for
    // the copy and unlocked before it is returned.
    unsafe {
        let handle = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
        let memory = GlobalLock(handle);
        if memory.is_null() {
            return Err(windows::core::Error::from(E_OUTOFMEMORY));
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), memory.cast::<u8>(), bytes.len());
        // Unlocking a block whose count drops to zero reports an error that
        // only means "no longer locked".
        let _ = GlobalUnlock(handle);
        Ok(handle)
    }
}

fn hglobal_medium(handle: HGLOBAL) -> STGMEDIUM {
    STGMEDIUM {
        tymed: TYMED_HGLOBAL.0 as u32,
        u: STGMEDIUM_0 { hGlobal: handle },
        pUnkForRelease: ManuallyDrop::new(None),
    }
}

fn stream_medium(stream: IStream) -> STGMEDIUM {
    STGMEDIUM {
        tymed: TYMED_ISTREAM.0 as u32,
        u: STGMEDIUM_0 {
            pstm: ManuallyDrop::new(Some(stream)),
        },
        pUnkForRelease: ManuallyDrop::new(None),
    }
}

fn wants(format: &FORMATETC, tymed: i32) -> bool {
    format.tymed & tymed as u32 != 0
}

#[allow(non_snake_case)]
impl IDataObject_Impl for DragData_Impl {
    fn GetData(&self, pformatetcin: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
        // SAFETY: COM passes a valid `FORMATETC`.
        let format = unsafe { &*pformatetcin };
        let formats = self.formats;
        if format.dwAspect != DVASPECT_CONTENT.0 {
            return Err(DV_E_DVASPECT.into());
        }

        if format.cfFormat == formats.descriptor {
            if !wants(format, TYMED_HGLOBAL.0) {
                return Err(DV_E_TYMED.into());
            }
            let items = self.items()?;
            let bytes = group_descriptor(&items)
                .map_err(|error| windows::core::Error::new(E_FAIL, error.to_string()))?;
            return Ok(hglobal_medium(global_block(&bytes)?));
        }
        if format.cfFormat == formats.effect {
            if !wants(format, TYMED_HGLOBAL.0) {
                return Err(DV_E_TYMED.into());
            }
            let effect = DROPEFFECT_COPY.0.to_le_bytes();
            return Ok(hglobal_medium(global_block(&effect)?));
        }
        if format.cfFormat == formats.contents {
            if !wants(format, TYMED_ISTREAM.0) {
                return Err(DV_E_TYMED.into());
            }
            let index = usize::try_from(format.lindex).map_err(|_| DV_E_LINDEX)?;
            let items = self.items()?;
            if !matches!(
                items.get(index).map(|item| item.kind),
                Some(ItemKind::File { .. })
            ) {
                return Err(DV_E_LINDEX.into());
            }
            let provider = Arc::clone(&self.provider);
            let stream: IStream = DragStream::new(Box::new(move || provider.open(index))).into();
            return Ok(stream_medium(stream));
        }
        Err(DV_E_FORMATETC.into())
    }

    fn GetDataHere(
        &self,
        _pformatetc: *const FORMATETC,
        _pmedium: *mut STGMEDIUM,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn QueryGetData(&self, pformatetc: *const FORMATETC) -> HRESULT {
        // SAFETY: COM passes a valid `FORMATETC`.
        let format = unsafe { &*pformatetc };
        let formats = self.formats;
        if format.dwAspect != DVASPECT_CONTENT.0 {
            return DV_E_DVASPECT;
        }
        let tymed = if format.cfFormat == formats.descriptor || format.cfFormat == formats.effect {
            TYMED_HGLOBAL.0
        } else if format.cfFormat == formats.contents {
            TYMED_ISTREAM.0
        } else {
            return DV_E_FORMATETC;
        };
        if wants(format, tymed) {
            S_OK
        } else {
            DV_E_TYMED
        }
    }

    fn GetCanonicalFormatEtc(
        &self,
        _pformatectin: *const FORMATETC,
        pformatetcout: *mut FORMATETC,
    ) -> HRESULT {
        if !pformatetcout.is_null() {
            // SAFETY: a non-null out pointer refers to a writable `FORMATETC`.
            unsafe { (*pformatetcout).ptd = std::ptr::null_mut() };
        }
        DATA_S_SAMEFORMATETC
    }

    fn SetData(
        &self,
        _pformatetc: *const FORMATETC,
        _pmedium: *const STGMEDIUM,
        _frelease: BOOL,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumFormatEtc(&self, dwdirection: u32) -> windows::core::Result<IEnumFORMATETC> {
        if dwdirection != DATADIR_GET {
            return Err(E_NOTIMPL.into());
        }
        let formats = self.formats;
        let offered = [
            Formats::format(formats.descriptor, TYMED_HGLOBAL.0),
            Formats::format(formats.contents, TYMED_ISTREAM.0),
            Formats::format(formats.effect, TYMED_HGLOBAL.0),
        ];
        // SAFETY: `offered` is a valid slice for the duration of the call,
        // which copies it.
        unsafe { SHCreateStdEnumFmtEtc(&offered) }
    }

    fn DAdvise(
        &self,
        _pformatetc: *const FORMATETC,
        _advf: u32,
        _padvsink: Ref<IAdviseSink>,
    ) -> windows::core::Result<u32> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn DUnadvise(&self, _dwconnection: u32) -> windows::core::Result<()> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn EnumDAdvise(&self) -> windows::core::Result<IEnumSTATDATA> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
}
