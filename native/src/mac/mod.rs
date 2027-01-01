//! The program on the Mac: its windows, what is drawn in them, and what macOS tells
//! it.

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
mod hotkeys;
mod listen;
mod login;
mod marks;
mod paint;
mod panel;
pub mod pictures;
mod playing;
mod policy;
#[cfg(test)]
mod soak;
mod sys;

use crate::app::words::words;
use objc2_app_kit::{NSAlert, NSApplication};

/// Runs the app till it is quit.
pub fn run() {
    let app = NSApplication::sharedApplication(sys::main_thread());
    host::make();
    host::as_set();
    app.finishLaunching();
    if let Err(e) = home::begin() {
        eprintln!("MonaPet: cannot start: {e}");
        let alert = NSAlert::new(sys::main_thread());
        alert.setMessageText(&sys::text("MonaPet"));
        alert.setInformativeText(&sys::text(&format!("{}\n\n{e}", words(app::language(&app::settings())).cannot_draw)));
        alert.runModal();
        return;
    }
    playing::mind();
    home::listen_as_set();
    app.run();
}
