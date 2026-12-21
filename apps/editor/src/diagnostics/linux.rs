use std::fmt::Write;

pub(super) fn append_to(report: &mut String) {
    let session = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        "Wayland"
    } else if std::env::var_os("DISPLAY").is_some() {
        "X11"
    } else {
        "unknown desktop"
    };
    let _ = writeln!(report, "Linux {} · {session}", std::env::consts::ARCH);
    let _ = writeln!(
        report,
        "Channel: {}",
        crosshair_platform::desktop::channel()
    );
}
