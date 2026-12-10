//! Tells the app when the operating system locks the user's session or the
//! machine goes to sleep, so App Lock can lock with it.
//!
//! | System | What is reported |
//! |---|---|
//! | Windows | Session lock and unlock, console and remote disconnects (`WM_WTSSESSION_CHANGE`) and suspend and resume (`WM_POWERBROADCAST`), received by a hidden window on a thread of its own. |
//! | macOS | Nothing yet: [`watch`] returns [`Error::SessionEventsUnsupported`]. The hook belongs on `NSWorkspace` (`screensDidSleepNotification`, `sessionDidResignActiveNotification`). |
//! | Linux | Nothing yet: same as macOS. The hook belongs on logind's `Lock` signal and `PrepareForSleep` over D-Bus, which needs a D-Bus client the app does not carry. |
//!
//! Where nothing is reported the app still locks on idle, on minimize and by
//! hand.

use crate::Result;

#[cfg(windows)]
#[allow(unsafe_code)] // Win32 window and message loop; each unsafe block states its invariant.
mod win32;

#[cfg(windows)]
use win32 as imp;

/// Something that happened to the user's session or the machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionEvent {
    /// The session was locked or disconnected: the lock screen of the system
    /// is up, or another user took the console.
    Locked,
    /// The session was unlocked.
    Unlocked,
    /// The machine is about to sleep or hibernate.
    Suspending,
    /// The machine woke up.
    Resumed,
}

/// Whether [`watch`] can report events on this system.
pub const fn is_supported() -> bool {
    cfg!(windows)
}

/// Keeps the subscription of [`watch`] alive; dropping it stops the events.
#[derive(Debug)]
pub struct SessionWatcher {
    #[cfg(windows)]
    // Held for its `Drop`, which stops the window thread.
    _inner: imp::Watcher,
}

/// Starts reporting session events to `handler`.
///
/// `handler` runs on a thread owned by this crate, not on the caller's, so it
/// must hand the event over (a channel, an atomic) and return.
pub fn watch(handler: impl Fn(SessionEvent) + Send + 'static) -> Result<SessionWatcher> {
    #[cfg(windows)]
    {
        Ok(SessionWatcher {
            _inner: imp::Watcher::start(Box::new(handler))?,
        })
    }
    #[cfg(not(windows))]
    {
        let _ = handler;
        Err(crate::Error::SessionEventsUnsupported)
    }
}

#[cfg(windows)]
impl SessionWatcher {
    /// Delivers `event` as if the system had sent it, to test the plumbing
    /// without locking the session.
    #[cfg(test)]
    fn inject(&self, message: u32, wparam: usize) {
        self._inner.inject(message, wparam);
    }
}
