#!/usr/bin/env bash
set -euo pipefail

session=$1
scope="test-$session"
if [[ $session == wayland ]]; then
    trap 'swaymsg exit >/dev/null || true' EXIT
    export APPIMAGE_EXTRACT_AND_RUN=1
    start_editor=("$image")
    engine=("$image" --engine)
else
    start_editor=("$bin/crosshair-editor")
    engine=("$bin/crosshair-engine")
fi
LD_LIBRARY_PATH="$bin" "$probe" overlay::linux::tests::native_overlay_pixels --ignored --exact | tee "$root/probe-$session"
grep -q '1 passed' "$root/probe-$session"

invoke() {
    "${engine[@]}" --ipc-scope "$scope" --command "$1"
}

"${start_editor[@]}" --software-rendering --no-input \
    --ipc-scope "$scope" --test-data-dir "$root/$session" &
editor=$!
for _ in {1..100}; do
    kill -0 "$editor"
    if invoke '{"type":"read_startup"}' > "$root/status" 2>/dev/null; then break; fi
    sleep 0.2
done
jq -e '.result.Ok.status.monitors | length > 0' "$root/status"
invoke '{"type":"set_visibility","visible":true}'
sleep 1
invoke '{"type":"read_startup"}' | jq -e '.result.Ok.status | .visible and .render_error == null'
invoke '{"type":"set_visibility","visible":false}'
invoke '{"type":"read_startup"}' | jq -e '.result.Ok.status.visible == false'
invoke '{"type":"quit","discard_unsaved":false}'
timeout 20 tail --pid="$editor" -f /dev/null
wait "$editor"
test -s "$root/$session/state.json"
touch "$root/passed-$session"
