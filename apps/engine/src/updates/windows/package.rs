use std::{
    fs::{File, OpenOptions},
    os::windows::fs::OpenOptionsExt,
    path::Path,
};

use anyhow::{Context, Result, ensure};
use crosshair_core::protocol::PRODUCT_VERSION;
use crosshair_platform::desktop::{self, Channel, Installation};

pub const DOWNLOAD: &str = "setup.exe";

pub fn current() -> Result<Installation> {
    let installed = desktop::current_installation()?
        .filter(|installation| installation.channel == Channel::Stable)
        .context("Install the desktop release to use updates")?;
    ensure!(
        installed.version == PRODUCT_VERSION,
        "The running and installed versions differ; reopen crosshair-rs"
    );
    Ok(installed)
}

/// This read handle denies writes and deletion until deployment completes.
pub fn locked_file(path: &Path) -> Result<File> {
    use std::os::windows::fs::MetadataExt;
    let metadata = std::fs::symlink_metadata(path)?;
    ensure!(
        metadata.is_file() && metadata.file_attributes() & 0x400 == 0,
        "The update must be a regular local file"
    );
    OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(path)
        .context("Could not lock the installer")
}

pub fn wide_path(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}
