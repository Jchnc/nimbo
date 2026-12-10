//! Whether the user asked the system to cut down on animation.

/// Whether the operating system is set to reduce motion: on Windows,
/// "Animation effects" turned off in the accessibility settings. Elsewhere
/// this is `false` until a probe exists for the system.
pub fn prefers_reduced_motion() -> bool {
    imp::prefers_reduced_motion()
}

#[cfg(windows)]
#[allow(unsafe_code)] // One Win32 query; the unsafe block states its invariant.
mod imp {
    use std::ffi::c_void;

    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };

    pub(super) fn prefers_reduced_motion() -> bool {
        let mut animations_on: i32 = 1;
        // SAFETY: the out pointer is a live `i32` and the query reads a BOOL
        // (a 32-bit integer) into it; the flags are zero for a read.
        let queried = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                Some((&raw mut animations_on).cast::<c_void>()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        };
        // When the query fails animations are assumed to be wanted.
        queried.is_ok() && animations_on == 0
    }
}

#[cfg(not(windows))]
mod imp {
    pub(super) fn prefers_reduced_motion() -> bool {
        false
    }
}
