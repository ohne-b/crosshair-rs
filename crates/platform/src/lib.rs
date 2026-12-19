//! Windows identity and authenticated local transport shared by the two native apps.
#[cfg(windows)]
pub mod desktop;
#[cfg(windows)]
pub mod foreground;
#[cfg(windows)]
pub mod http;
#[cfg(windows)]
pub mod identity;
#[cfg(windows)]
pub mod pipe;
