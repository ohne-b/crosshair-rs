#!/usr/bin/env bash
# Run only against the disposable Linux CI host with synthetic storage.
set -euo pipefail

output=${1:-target/validated-linux}
root=$(mktemp -d)
trap 'rm -rf -- "$root"' EXIT
export XDG_RUNTIME_DIR="$root/runtime" XDG_CONFIG_HOME="$root/config" XDG_DATA_HOME="$root/data"
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET SWAYSOCK
mkdir -m 700 "$XDG_RUNTIME_DIR"
dpkg-deb --extract "$output"/*.deb "$root/package"
bin="$root/package/usr/lib/crosshair-rs"
# Match the workspace test build. Only the packaged binaries get the update key.
probe=$(env -u CROSSHAIR_UPDATE_PUBLIC_KEY cargo test --locked --workspace --no-run --message-format json |
    jq -r 'select(.target.name=="crosshair-engine" and .executable != null) | .executable')
test -x "$probe"
image=$(realpath "$output"/*.AppImage)
test -x "$image"
"$bin/crosshair-engine" --build-info | jq -e --slurpfile meta "$output/linux.json" '. == $meta[0].configuration'

# An empty Wayland display should leave both applications on X11.
export bin root probe image
dbus-run-session -- xvfb-run -a -s '-screen 0 1600x900x24' bash -ec '
    openbox &
    xcompmgr -n &
    sleep 1
    WAYLAND_DISPLAY="" bash scripts/test-linux-session.sh x11
'

# Configure an isolated headless output. Keep the Wayland result independent
# of the compositor exit code, which does not propagate child failures.
export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1
cat > "$root/sway.conf" <<'EOF'
xwayland disable
output * mode 1600x900
exec bash scripts/test-linux-session.sh wayland
EOF
timeout 90 dbus-run-session -- sway -c "$root/sway.conf"
test -e "$root/passed-wayland"
