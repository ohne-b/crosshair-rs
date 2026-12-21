#!/usr/bin/env bash
# Build the same SDL revision as the Windows package. No system-wide installation.
set -euo pipefail

work="$(pwd)/target/linux-sdl"
mkdir -p "$work"
read -r version checksum < <(awk -F '"' '
    /^name = "sdl3-src"$/ { found=1 }
    found && /^version = / { version=$2 }
    found && /^checksum = / { print version, $2; exit }
' Cargo.lock)

curl --fail --location --retry 3 --proto '=https' \
    "https://static.crates.io/crates/sdl3-src/sdl3-src-$version.crate" -o "$work/sdl.crate"
echo "$checksum  $work/sdl.crate" | sha256sum --check
tar -xzf "$work/sdl.crate" -C "$work"
cmake -S "$work/sdl3-src-$version/SDL" -B "$work/build" -G Ninja \
    -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$work" -DCMAKE_INSTALL_LIBDIR=lib \
    -DCMAKE_C_FLAGS="-ffile-prefix-map=$work=SDL" \
    -DSDL_SHARED=ON -DSDL_STATIC=OFF -DSDL_TEST_LIBRARY=OFF -DSDL_TESTS=OFF -DSDL_EXAMPLES=OFF
cmake --build "$work/build" --parallel 3
cmake --install "$work/build" --strip
mkdir -p "$work/licenses"
cd "$work/sdl3-src-$version/SDL"
cp --parents LICENSE.txt src/video/yuv2rgb/LICENSE src/hidapi/LICENSE*.txt "$work/licenses"
