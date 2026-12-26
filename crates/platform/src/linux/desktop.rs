use anyhow::{Context, Result, ensure};
use rustix::{io::ioctl_fioclex, net::SocketAddrUnix};
use std::{
    env,
    os::{fd::BorrowedFd, unix::fs::FileTypeExt},
    path::{Path, PathBuf},
    sync::LazyLock,
};

/// Check before opening the display. Wayland consumes WAYLAND_SOCKET when
/// connecting, but input, window controls and diagnostics need the same choice.
pub fn is_wayland() -> bool {
    static WAYLAND: LazyLock<bool> = LazyLock::new(|| {
        ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"]
            .into_iter()
            .any(|name| env::var(name).is_ok_and(|value| !value.is_empty()))
    });
    *WAYLAND
}

/// Keep the launcher's Wayland connection for this process. Its children need
/// the display name to open independent connections.
///
/// # Safety
/// Call at single-threaded startup, before opening the display or IPC endpoint.
pub unsafe fn prepare_wayland_socket() -> Result<()> {
    let Ok(value) = env::var("WAYLAND_SOCKET") else {
        return Ok(());
    };
    if value.is_empty() {
        // SAFETY: Startup is single-threaded.
        unsafe { env::remove_var("WAYLAND_SOCKET") };
        return Ok(());
    }
    let fd: i32 = value.parse().context("Invalid WAYLAND_SOCKET")?;
    let metadata = std::fs::metadata(format!("/proc/self/fd/{fd}"))?;
    ensure!(metadata.file_type().is_socket(), "Invalid WAYLAND_SOCKET");
    // SAFETY: The descriptor is open and no other thread can close it yet.
    let socket = unsafe { BorrowedFd::borrow_raw(fd) };
    ioctl_fioclex(socket)?;
    if env::var_os("WAYLAND_DISPLAY").is_none_or(|name| name.is_empty())
        && let Some(peer) = rustix::net::getpeername(socket)?
        && let Some(path) = SocketAddrUnix::try_from(peer)?.path()
    {
        // Match the compositor's relative display name in the IPC scope.
        let path = Path::new(path.to_str()?);
        let runtime = env::var_os("XDG_RUNTIME_DIR").context("Missing XDG_RUNTIME_DIR")?;
        let display = path.strip_prefix(runtime).unwrap_or(path);
        // SAFETY: Startup is single-threaded.
        unsafe { env::set_var("WAYLAND_DISPLAY", display) };
    }
    Ok(())
}

fn xdg_home(variable: &str, fallback: &str) -> Result<PathBuf> {
    let absolute = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    absolute(variable)
        .or_else(|| absolute("HOME").map(|home| home.join(fallback)))
        .with_context(|| format!("Set {variable} or HOME to an absolute directory"))
}

pub fn local_app_data() -> Result<PathBuf> {
    xdg_home("XDG_DATA_HOME", ".local/share")
}

pub fn config_home() -> Result<PathBuf> {
    xdg_home("XDG_CONFIG_HOME", ".config")
}

pub fn channel() -> &'static str {
    option_env!("CROSSHAIR_LINUX_CHANNEL").unwrap_or("source")
}
