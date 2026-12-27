// The engine owns this bus name only while application filters are in use.
const service = "io.github.ohne_b.Crosshair.Focus";

function reportFocus() {
    callDBus("org.freedesktop.DBus", "/org/freedesktop/DBus",
        "org.freedesktop.DBus", "GetNameOwner", service, owner => {
            if (owner) {
                const window = workspace.activeWindow;
                callDBus(owner, "/io/github/ohne_b/Crosshair/Focus", service,
                    "Activated", window ? String(window.resourceClass) : "");
            }
        });
}

workspace.windowActivated.connect(reportFocus);
reportFocus();
