use std::fmt::Write;

pub(super) fn append_to(report: &mut String) {
    let session = if crosshair_platform::desktop::is_wayland() {
        "Wayland"
    } else if std::env::var("DISPLAY").is_ok_and(|value| !value.is_empty()) {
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
