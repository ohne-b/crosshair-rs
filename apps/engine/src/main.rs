#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::time::Instant;

mod app;
mod commands;
mod discord;
mod input;
mod ipc;
mod lifecycle;
mod overlay;
#[cfg(windows)]
mod probe;
mod runtime;
mod storage;
#[cfg(test)]
mod tests;
mod tray;
mod updates;
mod work;

fn main() -> anyhow::Result<()> {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    match arguments.first().map(String::as_str) {
        Some("--build-info") => {
            println!("{}", updates::build_configuration());
            Ok(())
        }
        #[cfg(target_os = "linux")]
        Some("--game-input") => input::run_helper(),
        Some("--update-helper") => updates::run_helper(&arguments[1..]),
        #[cfg(windows)]
        Some("--overlay-probe") => probe::run(&arguments[1..]),
        _ => {
            #[cfg(target_os = "linux")]
            // SAFETY: No workers or display connections have started yet.
            unsafe {
                crosshair_platform::desktop::prepare_wayland_socket()?;
            }
            runtime::run(lifecycle::Options::parse(&arguments)?)
        }
    }
}
