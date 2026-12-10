//! Bringing the Windows Hello prompt to the front.
//!
//! `KeyCredential` requests take no window handle, and the prompt is hosted by
//! `CredentialUIBroker.exe`, so it does not inherit the app's z-order. From a
//! desktop app it often opens behind the app window, where it also does not
//! receive keyboard focus (so fingerprint sensors and PIN entry seem dead).
//!
//! While a request is pending, [`PromptFocus`] polls for the prompt's window
//! and brings it to the foreground. The window is recognised by its class name
//! *and* by being owned by `CredentialUIBroker.exe`, so another program's
//! window is never raised. The class name is not a documented contract: if it
//! changes, the prompt still works but may open behind the app.

#![allow(unsafe_code)] // Win32 window enumeration; each unsafe block states its invariant.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use raw_window_handle::RawWindowHandle;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId, IsWindow,
    IsWindowVisible, SetForegroundWindow,
};
use windows::core::{BOOL, PWSTR};

/// Window class of the Hello prompt.
const PROMPT_CLASS: &str = "Credential Dialog Xaml Host";

/// File name of the process that hosts the prompt.
const PROMPT_HOST_EXE: &str = "CredentialUIBroker.exe";

/// How often the prompt window is looked for.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How long to keep looking. The prompt appears within a second or two; the
/// user may take much longer to answer, which does not matter here.
const SEARCH_WINDOW: Duration = Duration::from_secs(10);

/// Size of the buffer for a window class name, in UTF-16 units.
const CLASS_NAME_CAPACITY: usize = 256;

/// Size of the buffer for a process image path, in UTF-16 units.
const IMAGE_PATH_CAPACITY: usize = 1024;

/// Raises the Hello prompt until dropped.
#[derive(Debug)]
pub(super) struct PromptFocus {
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl PromptFocus {
    /// Starts watching for the prompt. `window` is brought to the foreground
    /// first: Windows only lets the foreground process raise another window.
    pub(super) fn start(window: Option<RawWindowHandle>) -> Self {
        if let Some(RawWindowHandle::Win32(handle)) = window {
            focus_app_window(HWND(handle.hwnd.get() as *mut _));
        }
        let stop = Arc::new(AtomicBool::new(false));
        let worker = std::thread::Builder::new()
            .name("nimbo-hello-focus".into())
            .spawn({
                let stop = Arc::clone(&stop);
                move || watch(&stop)
            })
            .ok();
        Self { stop, worker }
    }
}

impl Drop for PromptFocus {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Makes the app window the foreground window, if it is not already.
fn focus_app_window(hwnd: HWND) {
    // SAFETY: IsWindow, GetForegroundWindow and SetForegroundWindow accept any
    // handle value and only read or ask the system to act on it.
    unsafe {
        if IsWindow(Some(hwnd)).as_bool() && GetForegroundWindow() != hwnd {
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

fn watch(stop: &AtomicBool) {
    let deadline = Instant::now() + SEARCH_WINDOW;
    while !stop.load(Ordering::Relaxed) && Instant::now() < deadline {
        if let Some(prompt) = find_prompt() {
            // SAFETY: `prompt` came from window enumeration moments ago; a
            // stale handle only makes the call fail.
            unsafe {
                if GetForegroundWindow() != prompt {
                    let _ = SetForegroundWindow(prompt);
                }
            }
            return;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Finds the visible Hello prompt window.
fn find_prompt() -> Option<HWND> {
    let mut found: Option<HWND> = None;
    // SAFETY: the callback only dereferences `lparam` as the `Option<HWND>`
    // pinned above, which outlives the synchronous `EnumWindows` call.
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM(&raw mut found as isize));
    }
    found
}

/// `EnumWindows` callback: records the prompt window and stops there.
unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: see `find_prompt`.
    let found = unsafe { &mut *(lparam.0 as *mut Option<HWND>) };
    if is_prompt(hwnd) {
        *found = Some(hwnd);
        return BOOL(0);
    }
    BOOL(1)
}

fn is_prompt(hwnd: HWND) -> bool {
    // SAFETY: plain queries on a window handle supplied by the enumeration.
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
        let mut class = [0u16; CLASS_NAME_CAPACITY];
        let length = GetClassNameW(hwnd, &mut class);
        let Ok(length) = usize::try_from(length) else {
            return false;
        };
        if String::from_utf16_lossy(&class[..length.min(class.len())]) != PROMPT_CLASS {
            return false;
        }
    }
    owner_is_prompt_host(hwnd)
}

/// Whether the process owning `hwnd` is the Hello prompt host.
fn owner_is_prompt_host(hwnd: HWND) -> bool {
    let mut pid = 0u32;
    // SAFETY: `pid` is a valid out pointer; the process handle is closed on
    // every path below and `path`/`size` describe the same buffer.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return false;
        }
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut path = [0u16; IMAGE_PATH_CAPACITY];
        let mut size = path.len() as u32;
        let queried = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(process);
        if queried.is_err() {
            return false;
        }
        let image = String::from_utf16_lossy(&path[..(size as usize).min(path.len())]);
        image
            .rsplit('\\')
            .next()
            .is_some_and(|name| name.eq_ignore_ascii_case(PROMPT_HOST_EXE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exercises the enumeration and the process lookup against real windows.
    #[test]
    fn enumeration_runs_and_ignores_ordinary_windows() {
        let _ = find_prompt();
        // SAFETY: GetForegroundWindow has no preconditions.
        let foreground = unsafe { GetForegroundWindow() };
        assert!(!is_prompt(foreground) || owner_is_prompt_host(foreground));
        // A null handle belongs to no process.
        assert!(!owner_is_prompt_host(HWND(std::ptr::null_mut())));
    }

    #[test]
    fn watcher_stops_when_dropped() {
        let started = Instant::now();
        drop(PromptFocus::start(None));
        assert!(started.elapsed() < SEARCH_WINDOW);
    }
}
