//! Couchlab for people who start it from the Start menu: the same UI as
//! `couchlab ui`, but built as a Windows GUI program, so no console window
//! stays open. A second start opens the browser on the running instance.
//! Errors are shown in a message box because there is no console to print to.

#![cfg_attr(windows, windows_subsystem = "windows")]

use couchlab::server::{UiOptions, UiOutcome};
use couchlab::store::{self, Store};

fn main() {
    if let Err(e) = run() {
        show_error(&format!("Couchlab could not start.\n\n{e}"));
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let dir = store::default_data_dir();
    let store = Store::open(dir.clone()).map_err(|e| format!("Data folder {}: {e}", dir.display()))?;
    let opts = UiOptions { port: 0, adb_override: None, open_browser: true };
    match couchlab::server::run_ui(store, opts, |_| {}).map_err(|e| e.to_string())? {
        UiOutcome::AlreadyRunning(_) => Ok(()),
    }
}

#[cfg(windows)]
fn show_error(text: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(hwnd: *mut std::ffi::c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (t, c) = (wide(text), wide("Couchlab"));
    const MB_ICONERROR: u32 = 0x10;
    // SAFETY: both strings are NUL-terminated UTF-16 buffers that outlive the call.
    unsafe {
        MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), MB_ICONERROR);
    }
}

#[cfg(not(windows))]
fn show_error(text: &str) {
    eprintln!("{text}");
}
