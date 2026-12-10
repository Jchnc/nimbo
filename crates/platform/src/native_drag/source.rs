//! The drop source: decides when the drag is over.

use windows::Win32::Foundation::{
    DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, S_OK,
};
use windows::Win32::System::Ole::{DROPEFFECT, IDropSource, IDropSource_Impl};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};
use windows::core::{BOOL, HRESULT, implement};

/// Ends the drag when the left button is released (drop) or Esc is pressed
/// (cancel), and leaves the cursors to the system.
#[implement(IDropSource)]
pub(super) struct DragSource;

/// Whether Esc is held. The drag thread shares its input with the window that
/// has the keyboard focus, so the key does not always reach the drag loop as
/// a message.
fn escape_down() -> bool {
    // SAFETY: plain Win32 call; the high bit of the result is the key state.
    unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE.0)) < 0 }
}

impl IDropSource_Impl for DragSource_Impl {
    fn QueryContinueDrag(&self, escape_pressed: BOOL, key_state: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape_pressed.as_bool() || escape_down() {
            DRAGDROP_S_CANCEL
        } else if key_state.0 & MK_LBUTTON.0 == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    fn GiveFeedback(&self, _effect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}
