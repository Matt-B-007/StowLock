// SPDX-License-Identifier: GPL-3.0-or-later
//! The system asking StowLock to quit (a restart, shutdown or logout sends
//! SIGTERM; closing the terminal it was started from sends SIGHUP; Ctrl+C
//! sends SIGINT). It closes like you closed the window: settings saved and
//! a clean exit recorded, so the next start doesn't flag an unexpected close.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

static ASKED: AtomicBool = AtomicBool::new(false);
static CTX: Mutex<Option<eframe::egui::Context>> = Mutex::new(None);

extern "C" fn on_signal(_: libc::c_int) {
    // Only this: anything more isn't safe inside a signal handler.
    ASKED.store(true, Ordering::SeqCst);
}

/// Has the system asked StowLock to quit?
pub fn asked() -> bool {
    ASKED.load(Ordering::SeqCst)
}

/// The window to close when asked (set once it exists).
pub fn set_ctx(ctx: &eframe::egui::Context) {
    if let Ok(mut c) = CTX.lock() {
        *c = Some(ctx.clone());
    }
}

/// Listen for the system's quit signals. When one comes, the window is
/// asked to close (no "are you sure"); if it hasn't within a few seconds,
/// the clean exit is recorded and StowLock quits anyway.
pub fn install(paths: crate::config::AppPaths) {
    for sig in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT] {
        // SAFETY: the handler only stores to an atomic.
        unsafe {
            libc::signal(sig, on_signal as *const () as libc::sighandler_t);
        }
    }
    std::thread::spawn(move || {
        while !asked() {
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
        if let Some(ctx) = CTX.lock().ok().and_then(|c| c.clone()) {
            ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Close);
            ctx.request_repaint();
        }
        std::thread::sleep(std::time::Duration::from_secs(4));
        crate::report::mark_stopped(&paths);
        std::process::exit(0);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_handler_only_notes_the_request() {
        assert!(!asked());
        on_signal(libc::SIGTERM);
        assert!(asked());
        ASKED.store(false, Ordering::SeqCst);
    }
}
