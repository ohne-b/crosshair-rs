#!/usr/bin/env bash
set -euo pipefail

[[ $(uname -m) == x86_64 && $(uname -s) == Linux ]]
output="${1:-target/validated-linux}"
mkdir "$output"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
app="$work/AppDir"
bin="$app/usr/lib/crosshair-rs"
share="$app/usr/share"
docs="$share/doc/crosshair-rs"
version=$(node scripts/release.mjs version)
deb_version=${version/-/\~}
name="crosshair-rs-$version-linux-x64"
SOURCE_DATE_EPOCH=$(git log -1 --format=%ct)
export SOURCE_DATE_EPOCH
export CROSSHAIR_LINUX_CHANNEL=preview
if [[ -n ${CROSSHAIR_UPDATE_PUBLIC_KEY:-} ]]; then
    [[ -z $(git status --porcelain) ]] || { echo 'A release build requires a clean checkout.' >&2; exit 1; }
    export CROSSHAIR_LINUX_CHANNEL=release
fi

export LIBRARY_PATH="$PWD/target/linux-sdl/lib${LIBRARY_PATH:+:$LIBRARY_PATH}"
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=~"$'\x1f'"--remap-path-prefix=$PWD=."
profile=()
if [[ $CROSSHAIR_LINUX_CHANNEL == preview && ${GITHUB_EVENT_NAME:-} == pull_request ]]; then
    profile=(--config scripts/ci-preview.toml)
fi
cargo build --locked --release "${profile[@]}" -p crosshair-engine -p crosshair-editor
install -d "$bin" "$app/usr/bin" "$docs/Licenses" "$share/kwin/scripts"
install -m 755 "${CARGO_TARGET_DIR:-target}"/release/crosshair-{engine,editor} "$bin"
install -m 644 target/linux-sdl/lib/libSDL3.so.0 "$bin"
patchelf --set-rpath '$ORIGIN' "$bin/crosshair-engine"
ln -s ../lib/crosshair-rs/crosshair-editor "$app/usr/bin/crosshair-rs"
cp -R packaging/linux/kwin "$share/kwin/scripts/crosshair-rs"
install -Dm644 assets/logo.svg "$share/icons/hicolor/scalable/apps/crosshair-rs.svg"
install -Dm644 packaging/linux/crosshair-rs.desktop "$share/applications/crosshair-rs.desktop"
if [[ $CROSSHAIR_LINUX_CHANNEL == preview ]]; then
    sed -i 's|x-scheme-handler/crosshair-rs;|x-scheme-handler/crosshair-rs-preview;|' "$share/applications/crosshair-rs.desktop"
fi
desktop-file-validate "$share/applications/crosshair-rs.desktop"
install -m644 NOTICE.md LICENSE.md "$docs"
install -m644 assets/fonts/OFL.txt "$docs/Licenses/Manrope-OFL.txt"
install -m644 assets/icons/LICENSE "$docs/Licenses/Tabler-MIT.txt"
cp -R target/linux-sdl/licenses "$docs/Licenses/SDL"
node scripts/generate-notices.mjs "$docs/Licenses/third-party-rust.md" scripts/license-overrides.json x86_64-unknown-linux-gnu
if grep -aFl -e "$PWD/" -e "$HOME/" "$bin"/*; then
    echo 'Private build path in packaged binary.' >&2
    exit 1
fi

mkdir "$app/DEBIAN"
cat > "$app/DEBIAN/control" <<EOF
Package: crosshair-rs
Version: $deb_version
Architecture: amd64
Maintainer: ohne-b <192783337+ohne-b@users.noreply.github.com>
Section: games
Priority: optional
Depends: libc6 (>= 2.35), libgcc-s1, libfontconfig1, libxkbcommon0, libwayland-client0, libx11-6, libxcursor1, libxrandr2, libxi6, libxkbcommon-x11-0, libdbus-1-3
Recommends: pkexec, xdg-desktop-portal
Homepage: https://github.com/ohne-b/crosshair-rs
Description: Custom crosshair designer and desktop overlay
EOF
# A private checkout or umask can leave the control directory, KWin script
# and license files accessible only to the build user.
chmod -R u=rwX,go=rX "$app"
dpkg-deb --root-owner-group -Zxz -z6 --build "$app" "$output/$name.deb"
test "$(dpkg-deb --show --showformat='${Package} ${Version} ${Architecture}' "$output/$name.deb")" = "crosshair-rs $deb_version amd64"
rm "$app/DEBIAN/control"
rmdir "$app/DEBIAN"

# Pin the Type 2 runtime so packaging needs neither FUSE nor an unpinned AppImage tool.
fetch() {
    curl --fail --location --retry 3 --proto '=https' "$1" -o "$2"
    echo "$3  $2" | sha256sum --check
}
fetch https://raw.githubusercontent.com/AppImage/type2-runtime/20251108/LICENSE \
    "$docs/Licenses/AppImage-runtime.txt" aa154fc9070614bbe7921f89db11efd1dba7a1f3a41685958110e2230f9c0ca1
chmod 644 "$docs/Licenses/AppImage-runtime.txt"
fetch https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 \
    "$work/runtime" 2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
install -m755 packaging/linux/AppRun "$app/AppRun"
ln -s usr/share/applications/crosshair-rs.desktop "$app/crosshair-rs.desktop"
ln -s usr/share/icons/hicolor/scalable/apps/crosshair-rs.svg "$app/crosshair-rs.svg"
ln -s crosshair-rs.svg "$app/.DirIcon"
mksquashfs "$app" "$work/filesystem" -noappend -all-root -comp zstd -no-progress
cat "$work/runtime" "$work/filesystem" > "$output/$name.AppImage"
chmod 755 "$output/$name.AppImage"

"$bin/crosshair-engine" --build-info > "$work/configuration.json"
"$output/$name.AppImage" --appimage-extract-and-run --engine --build-info > "$work/image.json"
diff -u "$work/configuration.json" "$work/image.json"
node scripts/release.mjs linux-build "$output" "$work/configuration.json"
