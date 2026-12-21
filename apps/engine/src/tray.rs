#[cfg(windows)]
mod windows;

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
