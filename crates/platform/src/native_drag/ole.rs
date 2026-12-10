//! Runs the OLE drag on its own thread.
//!
//! `DoDragDrop` is a modal loop, and the drop target calls back into the
//! data object (on whatever thread started the drag) for every file it
//! copies. On the UI thread that would freeze the window and re-enter GPUI
//! from inside one of its event callbacks, so the drag gets a thread of its
//! own with its own message loop.

use std::sync::Arc;
use std::thread;

use windows::Win32::Foundation::{DRAGDROP_S_CANCEL, DRAGDROP_S_DROP};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{
    DROPEFFECT_COPY, DROPEFFECT_NONE, DoDragDrop, IDropSource, OleInitialize, OleUninitialize,
};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;

use super::object::DragData;
use super::source::DragSource;
use super::{DragEnd, DragProvider};
use crate::{Error, Result};

type Finished = Box<dyn FnOnce(Result<DragEnd>) + Send>;

pub(super) fn start(provider: Arc<dyn DragProvider>, finished: Finished) -> Result<()> {
    // GPUI captured the mouse for the press that began the drag; the drag
    // loop needs the capture for itself.
    // SAFETY: plain Win32 call; failing (no capture held) is harmless.
    let _ = unsafe { ReleaseCapture() };
    // SAFETY: plain Win32 call without arguments.
    let ui_thread = unsafe { GetCurrentThreadId() };
    thread::Builder::new()
        .name("nimbo-drag-out".to_owned())
        .spawn(move || finished(run(provider, ui_thread)))
        .map(drop)
        .map_err(|error| Error::Drag(error.to_string()))
}

fn run(provider: Arc<dyn DragProvider>, ui_thread: u32) -> Result<DragEnd> {
    // SAFETY: balanced with `OleUninitialize` below, on the same thread.
    unsafe { OleInitialize(None) }.map_err(|error| Error::Drag(error.to_string()))?;
    // Sharing the input state with the UI thread lets this thread take the
    // mouse capture the drag loop needs, as the press happened over there.
    // SAFETY: plain Win32 call without arguments.
    let worker = unsafe { GetCurrentThreadId() };
    // SAFETY: plain Win32 call on thread ids; a failed attach only means the
    // drag may not track the pointer outside the window.
    let attached = unsafe { AttachThreadInput(worker, ui_thread, true) }.as_bool();
    let end = drag(provider);
    if attached {
        // SAFETY: undoes the attach above.
        let _ = unsafe { AttachThreadInput(worker, ui_thread, false) };
    }
    // SAFETY: pairs the successful `OleInitialize` above.
    unsafe { OleUninitialize() };
    end
}

fn drag(provider: Arc<dyn DragProvider>) -> Result<DragEnd> {
    let data: IDataObject = DragData::new(provider).into();
    let source: IDropSource = DragSource.into();
    let mut effect = DROPEFFECT_NONE;
    // SAFETY: both interfaces are live for the call and `effect` is a valid
    // out pointer.
    let status = unsafe { DoDragDrop(&data, &source, DROPEFFECT_COPY, &mut effect) };
    if status == DRAGDROP_S_DROP {
        Ok(if effect == DROPEFFECT_NONE {
            DragEnd::Cancelled
        } else {
            DragEnd::Dropped
        })
    } else if status == DRAGDROP_S_CANCEL {
        Ok(DragEnd::Cancelled)
    } else {
        Err(Error::Drag(windows::core::Error::from(status).to_string()))
    }
}
