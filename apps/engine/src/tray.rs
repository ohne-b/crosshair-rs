#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::Worker;
#[cfg(windows)]
pub use windows::Worker;

use crosshair_core::Id;

#[derive(Clone, Copy)]
pub enum Action {
    Open,
    Toggle,
    Preset(Id),
    Quit,
    RetryQuit,
    DiscardQuit,
}
