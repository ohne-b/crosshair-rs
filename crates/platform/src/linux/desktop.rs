use anyhow::{Context, Result};
use std::{env, path::PathBuf, sync::LazyLock};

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
