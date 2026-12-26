#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

slint::include_modules!();

use std::time::Instant;

mod app;
mod diagnostics;
mod features;
mod platform;

fn main() {
    if let Err(error) = app::run() {
        let message = format!("crosshair-rs could not start.\n\n{error:#}");
        eprintln!("{message}");
        #[cfg(windows)]
        let text = crosshair_platform::identity::wide(&message);
        #[cfg(windows)]
        unsafe {
            use windows::{
                Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
                core::PCWSTR,
            };
            MessageBoxW(
                None,
                PCWSTR(text.as_ptr()),
                windows::core::w!("crosshair-rs"),
                MB_OK | MB_ICONERROR,
            );
        }
        #[cfg(target_os = "linux")]
        rfd::MessageDialog::new()
            .set_title("Crosshair-RS")
            .set_level(rfd::MessageLevel::Error)
            .set_description(&message)
            .show();
        std::process::exit(1);
    }
}
