//! Native identity and authenticated local transport shared by both processes.
#[cfg(any(windows, target_os = "linux"))]
mod framing;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{desktop, http, identity, pipe};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{desktop, foreground, http, identity, pipe};
