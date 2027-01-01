//! The program on Windows: its windows, what is drawn in them, and what Windows
//! tells it.

mod app;
mod assets;
mod audio;
mod buttons;
pub mod card;
pub mod cat;
mod dust;
mod follow;
mod glass;
mod home;
mod host;
mod listen;
mod marks;
mod paint;
mod panel;
pub mod pictures;
mod policy;
mod scroll;
#[cfg(test)]
mod soak;
mod sys;

use crate::app::words::words;
use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

/// Runs the app till it is quit.
pub fn run() {
    // Opened again, it is the one running that shows itself.
    if host::already_running() {
        return;
    }
    if host::make().is_err() {
        return;
    }
    sys::watch_input();
    // The pet has a thread to itself: nothing else that is done holds it up.
    let (told, ready) = std::sync::mpsc::channel();
    std::thread::spawn(move || home::live(told));
    if let Err(e) = ready.recv().unwrap_or_else(|e| Err(e.to_string())) {
        let said = words(app::language(&app::settings())).cannot_draw;
        // SAFETY: the texts outlive the box.
        unsafe { MessageBoxW(None, PCWSTR(sys::wide(&format!("{said}\n\n{e}")).as_ptr()), w!("MonaPet"), MB_ICONWARNING | MB_SETFOREGROUND | MB_TOPMOST) };
        leave();
    }
    host::as_set();
    home::listen_as_set();
    app::start_watching();
    let mut message = MSG::default();
    // SAFETY: the main thread's own queue.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    app::finish();
    host::finish();
    leave();
}

/// Ends the app there and then, the other threads with it. Not by `exit`, which has them
/// ended first, and all that is loaded put away after: Direct2D then waits for threads
/// of its own that are gone, and brings the app down as it closes.
fn leave() -> ! {
    // SAFETY: ends this very process; all there is to save is saved.
    unsafe {
        let _ = TerminateProcess(GetCurrentProcess(), 0);
    }
    std::process::exit(0)
}
