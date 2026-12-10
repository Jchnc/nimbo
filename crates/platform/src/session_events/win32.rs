//! The Windows side of session events: a hidden top-level window on its own
//! thread. A message-only window would not do, as it receives no broadcasts
//! such as `WM_POWERBROADCAST`.

use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetMessageW,
    GetWindowLongPtrW, MSG, PostMessageW, PostQuitMessage, RegisterClassW, SetWindowLongPtrW,
    TranslateMessage, UnregisterClassW, WINDOW_EX_STYLE, WM_CLOSE, WM_NCDESTROY, WM_POWERBROADCAST,
    WNDCLASSW, WS_OVERLAPPED,
};
use windows::core::w;

use super::SessionEvent;
use crate::{Error, Result};

const WM_WTSSESSION_CHANGE: u32 = 0x02B1;
const WTS_CONSOLE_DISCONNECT: usize = 2;
const WTS_REMOTE_DISCONNECT: usize = 4;
const WTS_SESSION_LOCK: usize = 7;
const WTS_SESSION_UNLOCK: usize = 8;
const PBT_APMSUSPEND: usize = 4;
const PBT_APMRESUMESUSPEND: usize = 7;
const PBT_APMRESUMEAUTOMATIC: usize = 0x12;

type Handler = Box<dyn Fn(SessionEvent) + Send>;

/// The window thread and the handle needed to stop it.
#[derive(Debug)]
pub(super) struct Watcher {
    /// The window, as an integer so the struct stays `Send`.
    hwnd: isize,
    thread: Option<JoinHandle<()>>,
}

impl Watcher {
    pub(super) fn start(handler: Handler) -> Result<Self> {
        let (ready_tx, ready_rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("nimbo-session-events".to_owned())
            .spawn(move || run(handler, &ready_tx))
            .map_err(|error| Error::SessionEvents(error.to_string()))?;
        match ready_rx.recv() {
            Ok(Ok(hwnd)) => Ok(Self {
                hwnd,
                thread: Some(thread),
            }),
            Ok(Err(reason)) => {
                let _ = thread.join();
                Err(Error::SessionEvents(reason))
            }
            Err(_) => Err(Error::SessionEvents(
                "the session watcher stopped before it started".to_owned(),
            )),
        }
    }

    /// Posts a raw message to the window, as the system would.
    #[cfg(test)]
    pub(super) fn inject(&self, message: u32, wparam: usize) {
        // SAFETY: posting to a window owned by a live thread; a failure only
        // means the window is gone.
        let _ = unsafe {
            PostMessageW(
                Some(HWND(self.hwnd as *mut _)),
                message,
                WPARAM(wparam),
                LPARAM(0),
            )
        };
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        // SAFETY: posting to a window owned by the thread joined below; if the
        // window is already gone the post fails and the thread has ended.
        let _ = unsafe {
            PostMessageW(
                Some(HWND(self.hwnd as *mut _)),
                WM_CLOSE,
                WPARAM(0),
                LPARAM(0),
            )
        };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// What the system said, as an event the app understands.
pub(super) fn translate(message: u32, wparam: usize) -> Option<SessionEvent> {
    match (message, wparam) {
        (
            WM_WTSSESSION_CHANGE,
            WTS_SESSION_LOCK | WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT,
        ) => Some(SessionEvent::Locked),
        (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK) => Some(SessionEvent::Unlocked),
        (WM_POWERBROADCAST, PBT_APMSUSPEND) => Some(SessionEvent::Suspending),
        (WM_POWERBROADCAST, PBT_APMRESUMESUSPEND | PBT_APMRESUMEAUTOMATIC) => {
            Some(SessionEvent::Resumed)
        }
        _ => None,
    }
}

fn run(handler: Handler, ready: &mpsc::Sender<std::result::Result<isize, String>>) {
    let class = w!("NimboSessionEvents");
    // SAFETY: plain Win32 call; `None` asks for this executable's module.
    let instance = match unsafe { GetModuleHandleW(None) } {
        Ok(instance) => instance,
        Err(error) => {
            let _ = ready.send(Err(error.to_string()));
            return;
        }
    };
    let class_def = WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: instance.into(),
        lpszClassName: class,
        ..WNDCLASSW::default()
    };
    // SAFETY: `class_def` is fully initialized and its name is a static string.
    // Registering twice (a second watcher) fails harmlessly: the class exists.
    let _ = unsafe { RegisterClassW(&class_def) };
    // SAFETY: creates a window of the class above; it is destroyed on this
    // thread before the thread ends.
    let hwnd = match unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class,
            w!(""),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )
    } {
        Ok(hwnd) => hwnd,
        Err(error) => {
            let _ = ready.send(Err(error.to_string()));
            return;
        }
    };
    // The window procedure reads the handler back from here; it is freed in
    // `WM_NCDESTROY`, the last message the window gets.
    let state = Box::into_raw(Box::new(handler));
    // SAFETY: `hwnd` is the window just created, owned by this thread.
    unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize) };
    // SAFETY: `hwnd` is valid; the call pairs with the unregister below.
    // Without the registration only the lock and unlock events are lost; the
    // power events still arrive, so the watcher runs on regardless.
    let registered = unsafe { WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) };
    let _ = ready.send(Ok(hwnd.0 as isize));

    let mut message = MSG::default();
    // SAFETY: the standard message loop of the thread that owns the window.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.as_bool() {
        // SAFETY: `message` was just filled in by `GetMessageW`.
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    if registered.is_ok() {
        // SAFETY: pairs the successful registration above.
        let _ = unsafe { WTSUnRegisterSessionNotification(hwnd) };
    }
    // SAFETY: the window is gone by now; unregistering the class is tidy-up.
    let _ = unsafe { UnregisterClassW(class, Some(instance.into())) };
}

extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_CLOSE => {
            // SAFETY: `hwnd` is this thread's window.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_NCDESTROY => {
            // SAFETY: reads and clears the pointer stored by `run`; the window
            // procedure is the only other user and gets no more messages after
            // this one.
            let state = unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) } as *mut Handler;
            if !state.is_null() {
                // SAFETY: the pointer came from `Box::into_raw` in `run` and
                // was just cleared, so it is freed exactly once.
                drop(unsafe { Box::from_raw(state) });
            }
            // SAFETY: ends the loop of the thread that owns the window.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => {
            if let Some(event) = translate(message, wparam.0) {
                // SAFETY: the pointer is either null or the live handler stored
                // by `run`, which outlives every message but `WM_NCDESTROY`.
                let state = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const Handler;
                if let Some(handler) = unsafe { state.as_ref() } {
                    handler(event);
                }
            }
            // SAFETY: forwards the untouched message to the default handler.
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;
    use crate::session_events::watch;

    #[test]
    fn session_and_power_messages_become_events() {
        assert_eq!(
            translate(WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK),
            Some(SessionEvent::Locked)
        );
        assert_eq!(
            translate(WM_WTSSESSION_CHANGE, WTS_REMOTE_DISCONNECT),
            Some(SessionEvent::Locked)
        );
        assert_eq!(
            translate(WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK),
            Some(SessionEvent::Unlocked)
        );
        assert_eq!(
            translate(WM_POWERBROADCAST, PBT_APMSUSPEND),
            Some(SessionEvent::Suspending)
        );
        assert_eq!(
            translate(WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC),
            Some(SessionEvent::Resumed)
        );
    }

    #[test]
    fn other_messages_are_ignored() {
        assert_eq!(translate(WM_WTSSESSION_CHANGE, 1), None);
        assert_eq!(translate(WM_POWERBROADCAST, 0x0A), None);
        assert_eq!(translate(0x0001, WTS_SESSION_LOCK), None);
    }

    #[test]
    fn the_watcher_delivers_what_its_window_receives_and_stops_on_drop() {
        let (tx, rx) = mpsc::channel();
        let watcher = watch(move |event| {
            let _ = tx.send(event);
        })
        .expect("the watcher starts");
        watcher.inject(WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK);
        watcher.inject(WM_POWERBROADCAST, PBT_APMSUSPEND);
        let wait = Duration::from_secs(5);
        assert_eq!(rx.recv_timeout(wait), Ok(SessionEvent::Locked));
        assert_eq!(rx.recv_timeout(wait), Ok(SessionEvent::Suspending));
        drop(watcher);
        assert!(rx.recv_timeout(wait).is_err());
    }
}
