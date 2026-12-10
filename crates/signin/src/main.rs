//! The sign-in window (Crumpet Fetch's `crumpet-fetch-signin`), as a program beside
//! `crumpet-store`. On Linux the store runs it rather than linking it, so that the store
//! itself starts on systems without the web engine the window needs. It lives in this
//! workspace so that one `cargo build` makes both.

// No console window on Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    crumpet_fetch_signin::main_with(&args)
}
