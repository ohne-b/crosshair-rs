pub mod client;
pub mod dialogs;
pub mod preview;
pub mod showcase;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{accessibility, frame};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{Com, accessibility, app_picker, frame};
