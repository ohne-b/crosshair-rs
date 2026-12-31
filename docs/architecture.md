# Architecture

Crosshair-RS targets Windows 11 x64 and Linux x64. The engine can run alone. Closing the
editor leaves shortcuts, animations and the overlay working.

[Editing](#editing) · [Animation](#animation) · [Input](#global-input) · [Rendering](#rendering-and-presentation) · [Storage](#ipc-storage-and-lifecycle) · [Updates](#updates-and-release-packaging) · [Validation](#performance-and-validation)

## Ownership and folders

| Component | Responsibility |
| --- | --- |
| [Engine](../apps/engine/src) | Owns state, input, tray, storage, rendering jobs, output and updates. Only the engine commits changes. |
| [Editor](../apps/editor) | Rust controllers own drafts and adapt state for compiled Slint views. Slint handles layout and interaction. |
| [Game Bar widget](../apps/gamebar) | C++/WinRT UWP XAML host for activation, connection and pixel presentation. The engine supplies finished frames. |
| [Core](../crates/core/src) | Documents, IDs, catalog, validation, bindings, animation and protocol. Independent of Slint, windows and files. |
| [Renderer](../crates/renderer/src) | Geometry, fonts, assets, effects, rasterization and caches. No input or persistence. |
| [Platform](../crates/platform/src) | Native identity, authenticated local transport and HTTP. |
| [Share codes](../crates/crosshair-sharecodes/src) | Offline conversion of CS2 and VALORANT codes. |

Keep validation in core. Pin dependencies and commit the lockfile. Use native Windows HTTP and Linux rustls, maintained SemVer and Minisign libraries and event-driven workers.

### Editor window

- **Startup.** Choose one [Winit renderer][slint-renderers] per process. Wait up to
  two seconds for the engine preference, then default to software. FemtoVG
  (OpenGL) takes effect next launch. If initialization fails before the window
  is ready, retry once with `--software-rendering` and keep the preference.
  This choice affects only the editor.
- **Window.** Default to 1280 × 800 logical pixels with a 960 × 640 minimum
  within the work area. Collapse the layer list and scroll the inspector as needed.
  The Win32 frame adapter uses Slint's public handle for caption hit testing,
  resize, maximize, Snap, system menu and keyboard shortcuts.
  Linux shares the caption buttons and uses Slint's Winit backend for window
  moves and edge resizing. The system title bar preference restores desktop
  decorations and hides the shared buttons.
- **Accessibility.** Support keyboard navigation, visible focus, screen-reader
  roles, names and values, Windows text scaling and reduced motion. Give icons
  accessible names and tooltips. Provide a second cue for color states. Menus
  and popovers dismiss on Escape or outside click and return focus.
- **Themes.** Share palette values across previews, controls and native frame.
  Windows contrast colors override the saved palette temporarily. Theme saves
  use settings revisions and leave input and overlay pixels alone.

Bundle Manrope and the used [Tabler icons][tabler-license] with their licenses.
Keep upstream notices and the [Slint GPLv3 attribution][slint-license]. The
GPL-3.0-only Game Bar SDK linking exception applies only to the widget host.
The [HTML mockup](design-preview.html) runs separately from the editor.

## Editing

### Crosshairs and profiles

Stable opaque IDs identify presets, layers, profiles, bindings and assets.
Names can change and never become paths. Serialize finite, bounded values
independently of pointer size and enum layout.

| Scope | State |
| --- | --- |
| Application | Schema, settings, output mode and monitor, master visibility, global toggle, library, asset index, profiles, active ID and revisions |
| Profile | Selection, shortcuts, action and movement inputs, Aim action and target, scale, offsets and saved positions |
| Preset | Ordered layers, favorite, manual order, document revision and engine edit order for recency |
| Layer | Visibility, lock, transform, opacity, typed content, effects and one optional animation per trigger |
| Binding | Display name, input assignments, action, optional target and enabled state |
| Session only | Pressed controls, overrides, Browse selection, playback, capture, previews, connections, caches, history and live update progress |

**Saved** presets are shared across profiles. New presets start with four arms.
Duplicate assigns new IDs and shares immutable assets. Keep at least one preset
and profile. Confirm affected references and replacement before deleting a
referenced preset. Apply changes atomically and support Undo.

Use one reference list for selection, preset shortcuts and Aim targets. Include
all three in replacement, duplication, portable exports, ID remapping and cache
warming. Profile switches preserve master visibility and rearm held inputs on release.

**Browse** equips a built-in design for the engine session without opening Designer,
changing visibility or touching history. A saved selection, preset shortcut or
profile switch replaces it. Restart restores the saved selection. Bookmarking
creates an independent, undoable copy with new preset and layer IDs in one
validated operation. It leaves the active design unchanged.

### Designer

1. **Edit.** Pin the draft to its document ID. A global shortcut can change
   the active overlay while typing. The header follows the active selection
   and edits stay with the open document.
2. **Preview.** Coalesce changes to one per display frame and send the final
   release. The engine validates the temporary document. Discard or disconnect
   clears the preview without affecting revisions, history or storage.
3. **Save.** Send the target ID, expected document revision and request ID.
   The engine serializes mutations and acknowledges with revisions and events.
   Selection and settings revisions are independent of document edits.
4. **Switch or close.** Offer Save, Discard or Cancel. Wait for save acknowledgement.
   Failures and disconnects preserve the draft. Reconnect requires deliberate
   retry. A stale revision returns current state for explicit conflict resolution.

Group each drag, stroke, color gesture or text edit into one local undo step.
Cancel restores the gesture's start. Target 100 entries within 32 MiB by
referencing immutable assets. Text fields keep their editing shortcuts.
Invalid or nonfinite input leaves the last valid value until editing finishes.

<details>
<summary>Canvas geometry and hit testing</summary>

- Toolbar Preview centers the design at 1:1, hides edit guides and routes drag
  and wheel input to the background. The editor decodes built-in scenes and local
  screenshots off the UI thread through the bounded image decoder. Scene data
  stays out of the document, engine and exports.
- At 100%, one design pixel equals one physical pixel regardless of Windows
  scaling. Anchor zoom at the pointer, pan in screen space and show the grid
  from 800%. Align cardinal rectangles before magnification. Rasterize curves
  and diagonals in viewport tiles up to 1024 × 1024. Include zoomed filter
  padding in clipping. Large filters or memory limits can reduce preview resolution.
  Magnified arcs use cubic curves about the native pivot. Keep native arc
  geometry for validation, output and export.
- Hit-test the topmost unlocked painted pixel. Transparent pixels pass through.
  For near misses, pick the closest painted pixel within handle tolerance.
  Locked layers remain selectable in the list and immutable.
- Move in whole pixels, retaining fractional starting offsets. Arrow keys move
  one pixel or ten with Shift. Shift snaps rotation to 15°. Changing the
  nine-point anchor preserves visual position. Discrete effect padding can
  change measured bounds by more than a pixel.
- Resize shapes on local axes about the opposite corner. Shift preserves aspect
  ratio. Crosshair handles change the gap in whole layer pixels, including from
  zero, without changing arm length, thickness or scale. Dot-only handles resize
  diameter. Scale multiple layers, images, text and drawings uniformly about
  the selection center.

</details>

### Imports and limits

**Portable JSON** embeds assets. Readers ignore optional metadata at the
document root. Reject duplicate required fields and unsupported versions.
Keep embedded state and asset records strict to avoid silently losing data. Validate the entire graph and remap IDs before
one atomic merge. Render new presets at every reachable scale and existing
presets at newly introduced scales. Replace all checks every combination
and requires confirmation and a backup. The storage
worker locks a staged preset against changes and deletion, validates it and
renders the preview from embedded assets. Commit the same bytes. Renaming
affects only the new copy. Cancel releases the lease.

**Share** reads the current draft. PNG uses transparent output. SVG keeps vector
shapes and text outlines, embeds cropped images at output resolution and
rasterizes outlines. SVG Gaussian blur and image sampling can differ from PNG.

**Native codes** use `CRS1-` and unpadded base64url around one checksummed
zlib stream. The UTF-8 JSON pair contains the name and ordered v1 layers with
nil IDs. Assign fresh IDs and validate with an empty asset map before preview.
Limit codes to 16,384 characters and expanded JSON to 256 KiB. Reject trailing
or truncated streams. The preview worker verifies layer and animation equality
before clipboard copy. Keep the v1 reader for future versions.

**Game codes** use the static design. The editor previews converted layers on a
worker and saves through `AddPreset`. Before copying a code, reimport it and
compare its raster to the draft at design scale. CS2 export uses the selected
monitor height or 1080p if unavailable.

**Showcase imports** follow a separate path.

1. The bot checks the signed JSON attachment URL from the Discord interaction.
   For a missing, invalid or expired URL, fetch the original post for a fresh one.
2. Reply privately with the URL in a Pages link fragment. The page clears the
   fragment and offers the registered editor protocol.
3. Accept only Game Bar's open action or a bounded showcase attachment path.
   A second editor forwards it over an authenticated session pipe.
4. The editor worker downloads only from Discord's attachment CDN with no
   redirects, a 15-second deadline and a 16 MiB cap. Admit one preset only.

| Resource | Limit |
| --- | --- |
| Library | 500 presets, 32 profiles, 256 bindings per profile |
| Preset | 64 layers, 20,000 freehand points, 1024 characters per text layer |
| Output | 1024 × 1024 physical pixels including outline and blur. Offsets add no area. Reject oversize output without clipping. |
| Image | 8 MiB source, 16 megapixels and 64 MiB decoded, 128 MiB scratch per job |
| Files | 8 MiB configuration excluding assets, 512 MiB portable JSON including base64 and metadata, 16 MiB SVG export |
| LRU caches | 32 MiB raster, 64 MiB decoded assets |

Enforce core limits across UI, imports and IPC. Check the entire live library's
portable size before accepting edits or imports, deduplicating by content.
Stream one bounded asset at a time through staging. Bound nesting, SVG elements
and paths, worker time and allocation. Eviction frees cache entries only.
Delete unused assets after a durable save and backup retention checks.
Test at and above each limit. Changes require measurements and review.

## Animation

Core evaluates one track per layer and trigger using monotonic elapsed time
supplied by the caller. Targets store only changed values. Reset restores
inheritance from Base. Validate unknown fields, types, enums, ranges and timing
even on disabled tracks. Migrate legacy single tracks to the matching trigger
with their settings and enabled state intact.

| Layer | Animated properties |
| --- | --- |
| All | X/Y, uniform scale, rotation and opacity |
| Crosshair | Also length, thickness, gap, dot diameter and arm/dot fill colors. Disabled dots stay off. |
| Rectangle, ellipse, triangle | Also fill color |

Add numeric deltas from Base and clamp the combined result. Preserve fractional
intermediates and the entered rotation delta, including full turns. Blend
premultiplied colors in Movement → Aim → Fire order, then apply layer opacity.
Releasing one trigger leaves other tracks active.

### Timing

New tracks start disabled with Hold, Smooth easing, One way, Return, no repeat,
150 ms duration per leg and zero delay. Duration and delay each allow 0–10,000 ms.

| Event | Transition |
| --- | --- |
| Fresh Hold | Start at Base after Delay. Hold the target for One way or return to Base for Back and forth. Repeat resets or reverses at each boundary without another delay. |
| Release | Reset immediately, Pause in place or Return from the current pose over one duration. At Base, finish immediately. Release during Delay cancels cleanly. |
| Hold again | Resume Pause or blend from the current Return pose to the target over one duration. Both skip Delay. |
| Press | Restart on each physical press. Play once and reset to Base. With Repeat, toggle looping and reset on stop. |
| Zero duration | After Delay, settle immediately without a timer. One-way Hold or one-way Repeat settles at target. Back and forth and single Press end at Base. Return and Reset are instant. |
| Reload | Clear all tracks on the effective design, including paused ones. Keep selection and visibility. Require release before restarting. |

Resolve Aim selection before delivering its trigger. A newly selected design
inherits held effects without synthesizing Press events. Lifecycle resets
require a fresh press.

### Preview and playback

- **Editor.** Preview uses a separate core session and the bitmap worker,
  without synthetic input. Send definition changes once per edit. Playback
  never dirties the draft or rebuilds inspector models, thumbnails or hit tests
  per frame. Disable canvas transforms during playback, allow panning and clear
  playback on Stop, leaving Animate, switching documents or closing.
- **Engine.** Sample once for both output modes. Strip definitions from samples.
  Keep generation and sample IDs separate from saved revisions. Bypass the static
  cache. Frame delivery skips state events, storage, tray and Discord updates.
- **Scheduling.** Allow one render in flight and sample current time after it
  finishes. Drop missed frames. Invalidate obsolete selection, definition, reset
  or output generations. Cap presentation at 60 per second without changing
  global timer resolution.
- **Idle.** Disabled, empty, hidden, paused, settled and unchanged tracks need no
  frames. Skip rasterization for hidden or unavailable outputs. Resume from
  timestamps. Lock and suspend reset playback.
- **Bounds.** Check endpoints and every sampled pose. Rotation and scale can
  exceed limits between valid endpoints. Keep the last valid bitmap, stop
  playback and report the error once. Preserve shared anchors and raster origins.

Thumbnails, pickers and image exports use Base. Native documents, layer
clipboard, profiles and backups keep animation definitions.

## Global input

### Devices

- **Keyboard.** Register Raw Input with `RIDEV_INPUTSINK` and handle `WM_INPUT`
  in the engine. Store physical scan codes, extended keys and sided modifiers.
  Layout changes affect labels only. Track pressed state per device.
- **Mouse.** Register only for bindings, capture, pending releases or active
  roles, considering saved animations, Browse and drafts before selection.
  Ignore motion immediately. Wheels are pulses. Preserve releases under 8 kHz load.
- **[SDL gamepads](https://wiki.libsdl.org/SDL3/CategoryGamepad).** The message
  thread opens mapped devices for controller capture or active profile/global
  bindings. Store control names and track holds per device. Require neutral on
  connection and separate press/release thresholds for sticks and triggers.

Observe input globally and pass it through. Never suppress, inject, reserve
gameplay keys, poll key state or log keys or foreground apps. The app filter
controls visibility only.

### Linux desktop input

On X11 use XI 2.1 raw key and button events, without grabs or motion.
Translate Xorg evdev positions into the same scan codes and sided modifiers
as Windows. Both platforms share chord dispatch, controller handling and
animation state.

Wayland binding capture is limited to the focused editor and its current
capture token. The optional gameplay reader uses a system-installed executable
and an explicit authorization prompt. It opens local seat keyboards and mice
read-only and drops privileges before processing requests. Subscribe to configured
controls with per-client evdev masks. Session loss, lock, suspend or broken
transport ends access. Never expose device handles through editor IPC.

### Capture and dispatch

1. Pin each capture token and pending Aim picker to the initiating profile.
   Cancel on profile change. Ignore delayed results from older tokens.
   Commit a saved Aim action and its target ID together or keep the prior pair.
2. Suspend dispatch during capture. Wait for already-held controls to release.
   Accept keyboard chords, mouse buttons 1–5 and mapped gamepad controls.
   Aim, Fire, Movement and Hold to hide require release. Reload and ordinary
   press actions also accept wheel and Pause.
3. Check all roles for conflicts even without animations. Offer Replace or Cancel.
   Commit keyboard and controller assignments atomically. Clearing assignments
   keeps a shortcut's name and target. Recording enables the shortcut.
4. Restore dispatch on commit, cancellation, editor disconnect or 30-second
   lease expiry. Require release before rearming captured controls.

The most specific matching chord wins. Shift+E beats E, but E alone can fire
while Shift is held. Reject equally specific ambiguous matches. Dispatch one
action per down edge, ignoring repeats. Aim and its animation share that event.
Movement starts with the first direction and ends with the last release,
including opposing directions. Releasing a required modifier ends its hold.
A second device can keep the same trigger held.

### Selection and visibility

- A preset shortcut selects the base. Aim can hold or latch a saved target over
  it. Release reveals the latest base, including Browse. Ordinary selection
  clears a latch and updates the base even during a hold.
- `EngineStatus.enabled` is the master switch. `visible` is effective output.
  Master Off clears overrides and playback. Only the master controls and Aim
  toggle can reenable it. Hold to hide overrides Aim. Animation opacity never
  changes the switch. See [Aim actions](usage.md#aim).
- App assignments map the same identities as visibility rules to profile IDs.
  Resolve both on focus or settings changes, separately for live and pending
  output. `EngineStatus.active_profile` reports the effective profile. A missing
  match falls back to `AppState.active_profile`, the manual selection. Focus
  changes leave the document, history and saved state untouched.
- On Windows subscribe to `EVENT_SYSTEM_FOREGROUND` only when a pending or
  committed visibility rule or profile assignment needs a match.
  Unknown focus hides either filtered mode with a nonempty list. Keep only the
  current executable name in memory. Report visibility reason or hook failure
  to the editor.
- When cursor hiding is enabled on Windows, watch cursor show, hide and shape
  events. Apply the system cursor's visibility to both outputs without changing
  the master switch. Keep no pointer coordinates.
- Profile or binding changes, capture, lock, suspend, output changes, import,
  reset and shutdown clear runtime holds and require release. Continue consuming
  releases during blocked operations. Device removal or remapping releases
  only that device's holds and preserves the latch. Closing the editor leaves
  gameplay holds and playback intact.

## Rendering and presentation

The shared renderer produces overlays, previews and thumbnails. Slint adds
the grid and handles. Resolve paths, transform around the anchor, pad bounds,
rasterize fill and outline, blur and composite in layer order using premultiplied
sRGB pixels. Use tiny-skia, [DirectWrite glyph outlines][directwrite] and resvg.

Cache static results by document revision, output scale, assets and font identity.
Render on relevant changes only. Prewarm shortcut targets within budget. On a
cache miss, cancel superseded jobs and present only the newest valid result.

<details>
<summary>Layer and pixel rules</summary>

- Crosshairs have 1–32 evenly spaced arms with independent enable flags.
  Support rectangles, triangles, chevrons, arcs, T shapes, images and legacy
  text. Repeat resolved content around enabled positions. Preserve open gaps
  through outlines. Zero-size components paint nothing.
- Preserve vector drawing and eraser strokes. Erase only within the layer.
  Keep image crops nondestructive and outline the alpha silhouette.
- Decode PNG, JPEG, static SVG and the first GIF frame. Normalize orientation
  and mark static imports. Reject scripts, network, external files and fonts,
  unsupported references and unbounded data URLs. Preserve supported vector
  source for resizing. Never open imported SVG in a browser.
- Preserve editable legacy text, including circular layout. Orient glyphs
  tangentially and bound repeats by shaped advances and circumference.
  Require explicit fallback for missing fonts or unsupported color glyphs.
  Never embed installed fonts in exports.
- At output scales above 1×, keep transformed coordinates exact across layers
  and antialias edges between pixels. Canvas zoom and layer resizing still use
  the design pixel grid.
- At 1× and below, align rectangular contours using final pixel spans.
  Keep integer edges crisp with at most half a pixel of center error. Antialias
  fractional and rotated geometry. Use identical rounding on both outputs.
  Opposing arms share the dot axis. Different gap and stroke parity can shift
  painted span by one pixel. If snapping closes a positive gap or clips the dot,
  use centered antialiased geometry. Preserve saved dimensions and output bounds.

</details>

### Desktop

Set Per-Monitor DPI Awareness V2 before window creation. Use a compact Win32
window with `WS_EX_LAYERED`, `WS_EX_TRANSPARENT`, `WS_EX_TOPMOST`,
`WS_EX_TOOLWINDOW` and `WS_EX_NOACTIVATE`. Swizzle premultiplied RGBA to BGRA
once for `UpdateLayeredWindow`. Keep focus and input with the foreground app.

Position against physical monitor bounds. Persist display identity, fall back
to primary on disconnect and restore the preferred display on return.
Recalculate on DPI, resolution, orientation or display changes. Avoid full-screen
buffers, continuous timers and attempts to draw on the secure desktop.

### Linux presentation

Choose the display backend before connecting. The editor and engine use the
same display name for IPC, but each opens its own Wayland connection. Only
the process that received `WAYLAND_SOCKET` may use that socket.

Use one compact, input-transparent surface on a Wayland compositor with
Layer Shell, or an ARGB window with an empty X11 input shape. The display
worker owns its connection. Coalesce superseded frames. On Wayland, account
for fractional scale and viewport padding and wait for buffer release before
reuse. A static overlay needs no refresh timer.

Linux text uses Parley for shaping and Skrifa for outlines. Both renderers
use the bundled Manrope face, the same placement rules and tiny-skia paths.
System font availability can differ between machines.

Keep Windows executable rules and case-sensitive `linux:` identities distinct.
For nonempty rules watch the X11 active window, the optional Plasma script
or advertised foreign toplevel activation. Keep live handle mappings only
while needed. Unknown focus hides the overlay for either filtered mode.

### Game Bar

The [widget][gamebar-ipc] receives bounded binary frames carrying version,
generation, dimensions, stride, premultiplied BGRA, position and visibility.
Check lengths and overflow. Present the newest generation without interpolation.
Test physical placement across widget DPI scales. Fullscreen coverage depends
on [Game Bar support][gamebar-limits]. Never inject into games or bypass restrictions.

**Switching outputs** requires explicit selection and one visible output at most.

1. Prepare the destination hidden. Require acknowledgements matching generation
   and actual bitmap state. Only authenticated frames establish pinning,
   click-through and readiness. Keep the old mode if preparation fails.
2. Clear the old output before activating the new one with a distinct generation.
   On return to Desktop require a blank acknowledgement or a signaled handle
   for the last authenticated widget process. A broken pipe proves neither.
3. If activation fails and blanking is unconfirmed, keep Desktop hidden.
   Retain the blank request as the newest frame and explain that the widget
   must reconnect. Blank on engine disconnect or Quit. Retry with bounded
   backoff only while requested or pinned.

Settings, full imports and reset/recovery share this transition. Keep observing
input while storage commits. Preserve intervening changes and ignore queued
timeouts once commit begins.

Track window lifetime separately. The widget holds a session-specific
delete-on-close file in package temporary storage even when Win+G hides it.
Final view close or suspension releases it and exits. The engine watches
directory changes and checks the sharing lock.

## IPC, storage and lifecycle

### Execution and IPC

One engine message thread serializes mutations and dispatches input. A bounded
storage queue, cancellable render worker and separate native tray/dialog thread
keep file access, decoding and modal windows off that thread. Post completions
back to the owner. Updates create a worker only while active. Post the latest
preview to Slint's event loop without blocking it on I/O.

| Connection | Admission and identity |
| --- | --- |
| Desktop control | Up to two clients with bounded readers and writers. Reserve the first pipe instance, reject remote clients and restrict access to the user's logon session. Verify peer executable names, shared directory, user, session, build and protocol. Separate instance names for source, Preview and release. |
| Linux control | Use a private, session-scoped Unix socket under `$XDG_RUNTIME_DIR`. Verify peer credentials, session and sibling executables. Separate AppImage mounts must match the expected sibling bytes. |
| Widget | One AppContainer pipe connection. Check registered package, version, path and logon session. The widget checks server user, session and executable against the desktop installation record. |

**Control protocol v17** uses length-prefixed UTF-8 JSON with 1 MiB frames,
bounded requests and incomplete-frame deadlines. Snapshot and asset replies
carry up to 64 KiB per chunk, encoded as standard padded Base64.
Rebuild both binaries together.
Check connection epochs on delivery and order status independently. Reject
stale responses by ID and revision. Use typed commands and engine-issued
staging tokens. Never expose arbitrary file or process execution.

**Reconnect** returns a bounded immutable snapshot token and index. Read documents
in chunks from one revision, assembling one document at a time within 8 MiB.
Apply later events only after completion. Limit retained snapshots and expire
abandoned tokens. No periodic state polling.

### Durable state

Resolve the [data directory](data-and-privacy.md) through Windows Local AppData
or the Linux XDG data home. Linux uses an exclusive file lock across sessions,
syncs the containing directory on replacement and uses XDG autostart entries.
Check legacy package data before first installed use. Only the engine writes
state and assets. The editor may write staging files.

1. Acquire a session instance mutex and per-user lifetime storage lock before
   migration or writing. Refuse a second session. A separate per-user update
   lock protects deployment handoff.
2. Debounce committed changes for 300 ms, at most two seconds. Commit assets
   before references. Write and flush a complete temporary snapshot alongside
   the live file, replace atomically and retain a known-good backup. Make the
   first save recoverable before marking the library initialized.
3. Flush before updates or Quit. Failure blocks installation. On failed Quit
   keep the engine alive and offer Retry, Export recovery data, Cancel or
   explicit Discard and quit, including from the tray.
4. Forced termination can lose changes still in memory. Keep the last durable
   snapshot and report recovery on launch. Preserve originals on corruption,
   missing assets, disk or permission failures. Offer recovery, export or backup.
   Only new installs and confirmed resets get defaults.

<details>
<summary>Schema migration</summary>

State and portable writers emit v5. Readers also accept v1–4. Reject unknown
versions and mismatched portable and embedded versions. Layer clipboard uses v4.
Migrate in memory, preserve geometry and assets, and back up the validated
original bytes on first atomic save. Test each migration.

- v1 adds nonconflicting action defaults with Aim at No action.
- v2 retains actions and adds nonconflicting movement defaults.
- Earlier profiles without controller slots get empty assignments. Retire
  obsolete per-shortcut hold/toggle variants without converting them to Aim.
  Reject unknown or malformed actions.

</details>

### Processes

Concurrent launches converge on one engine and one editor through an
authenticated handshake. The editor exits fully on close. A crash leaves the
engine running. An open editor can request restart after engine failure and
keep its draft. Disconnects never trigger automatic respawn.

- **Tray.** Native menus own focus and keyboard navigation. Load optional dark
  menu support from System32 on the tray thread. Fall back to system styling
  for contrast themes or missing exports. Release menu handles on every exit.
  Quit closes the editor, blanks the widget, releases input and tray resources,
  flushes state and exits.
- **Startup.** The installed user's Run entry starts the engine with `--startup`.
  Launch at sign-in defaults off and show-on-launch defaults on. Crash recovery
  and updates restore visibility. Read Windows startup approval on demand.
  Reconcile imports and changes on the storage worker. If saving fails, restore
  the Windows registration or the previous Linux autostart file contents. Leave
  intervening desktop edits in place and report the rollback failure on Linux.
- **Activation.** Channel-specific URI handlers launch fixed editor or engine
  executables. The engine opens the registered widget through Game Bar.
- **Diagnostics.** Help works offline. Collect a Windows snapshot only on
  request, show it before copying and discard pending results on dismissal.
  Keep input and private paths out of reports. No automatic uploads.

### Discord presence

The engine sends [limited activity data](data-and-privacy.md#network-and-input)
over local Discord IPC. Missing preferences default to enabled. Preserve
explicit opt-outs. Application ID `1570691376738209834` uses the uploaded
`crosshair_rs` logo.

One lazy worker with a 256 KiB stack keeps only the newest state. Debounce for
350 ms, send at most once per five seconds and back off reconnects from 1 to
60 seconds. Limit operations to 500 ms and frames to 64 KiB. Disable clears
activity, closes the pipe and parks the worker. Exit attempts a bounded clear
and joins it.

## Updates and release packaging

The engine owns update progress across editor restarts. By default, check
once per editor launch. Users can disable checks or refresh manually. The
headless engine never polls GitHub. Download and installation each need
explicit user action.

### Manifest and authenticity

- **Stable.** Fetch `latest-v2.json` from the latest GitHub release. Only an
  HTTP 404 permits trying `latest.json`. Invalid metadata stops the check.
  Use GitHub's latest-release API to distinguish a missing stable release
  from a missing asset.
- **Include prereleases.** Choose the highest supported SemVer with a manifest
  from GitHub Releases. Prefer `latest-v2.json` within that release, then
  `latest.json`. Ignore drafts and unrelated releases. Keep suffixes,
  require tag and manifest versions to agree and never downgrade. Limit each
  page to 100 entries and 2 MiB, with 20 MiB and 20 seconds total. Fail on
  truncated history. Change channels only while idle, block checks during
  commit and clear the previous offer after success.
- **Verification.** Cap metadata at 64 KiB. Schema 2 uses
  `platforms.windows-x86_64-nsis`. Ignore display metadata such as notes and dates.
  Check the version and exact release URL for `crosshair-rs-VERSION-windows-x64-setup.exe`.
  Allow only official GitHub asset redirect hosts. Verify the base64 Minisign
  signature with the compiled public key and require trusted comment
  `desktop:VERSION`. Key rotation needs a reviewed trust transition.

### Linux packages and updates

Publish schema 2 for all three installers in `latest-v2.json`. Readers select
only the installed package format and ignore additional fields and platforms.
Keep required fields and their meanings stable. New optional fields and
platforms need no schema change.

Generate a Windows-only `latest.json` from the same data while supporting
older Windows clients that reject extra fields. Once support for those builds
ends, publish the unified content as `latest.json` alone. Clients that shipped
during the transition already recognize both names.

Bind each verified Minisign comment to the package kind, architecture and
release version.
The manual publisher authenticates the validated x64 AppImage and Debian
package alongside the Windows setup. Never rebuild them during publication.

Replace an AppImage only after matching the running file identity and
validating a staged sibling. Retain the previous image until startup is
acknowledged. For Debian upgrades, the installed helper verifies the private
copy again under system authorization before invoking the package manager.
Release the state lock before restarting. Restore visibility and editor
intent from the update journal.

### Windows install and restart

1. **Download** streams to private staging for at most ten minutes and 512 MiB
   received. Show bytes and a percentage only for known totals. Cancel removes
   partial files. Verify and lock the installer against changes and deletion.
2. **Install and restart** flushes storage and rechecks registered installation,
   running version, signature, digest and byte count. Journal the target and
   restart intent privately. A temporary engine copy inherits handles, checks
   its bytes against the installed parent, verifies user and logon session
   and authenticates setup before signaling readiness.
3. The engine closes the editor and exits. The coordinator waits for the parent
   and exact registered editor process, then runs setup with `/S /UPDATE` under
   the user's privileges.
4. Check registered location and version before restarting the registered
   engine. If Windows needs a restart, prompt and leave the app closed.
   On startup reconcile the journal, restore intent and report failures in
   Settings. Retain the journal while registration is newer than the running
   engine. Recheck installed state before retrying.

### Packaging and publication

**Desktop.** [Packaging](../scripts/package-windows.ps1) bundles the binaries,
licenses, artwork and optional widget installer. NSIS loads the desktop plug-in
in process. Windows Installer owns files, shortcuts, protocols, upgrades and rollback.
Installation identity follows executable location regardless of elevation.
Personal setup drops split-token elevation within the same account.

Check 64-bit machine registration before the user's registration. Manual setup
preselects the installed folder. Moving creates a per-user installation in one
transaction and requires confirmation for a shared install. Silent reinstalls
and updates keep scope and directory. Both scopes use per-user data. Legacy
all-in-one MSIX installs require one manual migration. Preview and source
builds cannot consume production updates.

**Game Bar.** Include the per-user widget by default and follow existing
registration on update. Verify component hashes, desktop version and channel.
The helper requests same-account administrator approval and calls
`PackageManager.AddPackageByUriAsync` with `AllowUnsigned`. Keep shared VCLibs
when removing the widget. Never install certificates or enable Developer Mode.

| Widget metadata | Value |
| --- | --- |
| Package | `OhneB.crosshair-rs.GameBar` with `.Preview` suffix for development |
| Publisher | `CN=ohne-b, OID.2.25.311729368913984317654407730594956997722=1` |
| Application / extension | `Widget` / `CrosshairOverlay` |
| Runtime | Microsoft.VCLibs.140.00 x64 ≥ 14.0.33519.0. Verify pinned hash, identity and Microsoft signature. |
| Fourth Windows version component | Alpha `N`, beta `20000+N`, rc `40000+N` for `0 ≤ N < 20000`. Stable uses `65535`. Applies to executable and package metadata. |

Validation retains immutable `windows-SHA-RUN-ATTEMPT` artifacts for 14 days.
The [release workflow](CONTRIBUTING.md#releases) checks commit, flags, version,
public key and payload hashes before signing the validated installer.

## Performance and validation

These are targets. Use release builds, repeatable synthetic fixtures and ETW/WPR
or equivalent traces. Record commit, CPU, RAM, GPU and driver, Windows and Game Bar
versions, resolution, scaling, refresh and power mode. Report warm and cold
p50, p95 and worst results by process, including incremental Game Bar cost.
Document measurements before changing a budget.

| Scenario | Target |
| --- | --- |
| Static desktop with editor closed | Average engine CPU below 0.1% over 60 quiet seconds. No periodic render, IPC or network work. |
| Private working set | Warm engine ≤32 MiB and idle editor below 120 MiB with ordinary presets. Measure cache-heavy fixtures separately. |
| Cached switch | Input to native submission p95 below 5 ms. Measure displayed latency separately. |
| Live editing | Preview p95 below 16 ms. Maximum jobs stay cancellable. |
| Animation | At most 60 presentations/s. Measure first trigger, frame times, CPU and memory on simple and complex designs. |
| Game Bar | Compare CPU, GPU and memory to Game Bar alone. No idle redraws. |
| Stress | Bound memory and handles under rapid switching, 8 kHz input, maximum assets and repeated mode changes. Preserve releases and reject stale frames. |

<details>
<summary>Required automated coverage</summary>

| Owner | Required automated coverage |
| --- | --- |
| Core | Bounds/references/revisions, history, transactions, profiles, action input/release tracking and fake-clock animation timing/retrigger/repeat/pause/reset. |
| Renderer | Goldens for every layer/effect, channels/alpha, overlap, odd/even alignment, text/circular text, crop/SVG/blur, 100/125/150/175/200% cases. |
| Storage | Round trips/migrations/newer versions, corruption/assets, interrupted save/failed Quit, disk/access failures, aggregate export-size admission and full-limit backup/restore, two-session exclusion. |
| IPC | Oversize/truncated/timeouts, coherent multi-frame snapshot during mutation, stale/wrong build, reconnect and denied user/session/package identities. |
| Editor | Focus/capture, validation, pinned edit target, conflicts/reconnect, history/selection, preview generations, update states. |
| Updates | Bad manifest/redirect/signature/version/publisher, relabeled old package, cancel/full disk, interrupted helper/deployment/recovery. |
| Packaging | Derived version, files/notices, stable identity, signatures, install/upgrade fixtures. |

</details>

### Linux checks

Run the synthetic suite under a composited X server and headless Wayland.
Check monitor selection, offset, hiding, input transparency and the surviving
engine after editor close. In real Plasma and X11 sessions compare game-only,
hidden, static and animated frame times. Test fractional scaling, display
changes, session lock, local permission revocation and controller removal.
Record compositor, driver, direct scanout and VRR alongside the process budgets.
A headless test cannot qualify fullscreen games or displayed latency.

### Optional Windows checks

- Capture physical pixels at 1080p, 1440p and 4K with 100–200% scaling in 25%
  steps. Include mixed DPI, portrait, negative coordinates, monitor reconnect,
  sleep, wake and refresh changes.
- Verify pinning, transparency, chrome, focus and click-through in windowed,
  borderless and fullscreen modes. Record game build, API, mode and widget
  outcome for D3D11/12, Vulkan and OpenGL.
- Exercise AltGr, sided modifiers, numpad, Pause, PrintScreen, multiple devices,
  held disconnects and reconnects. Test mapped triggers and sticks with the editor closed.
- Check keyboard and screen-reader access, high contrast, scaling, undo,
  picker cancellation, simultaneous triggers, Browse restoration and slow renders.
- Try concurrent launch, crashes, disabled startup and Quit with a pinned widget.
  Check for orphan processes and test interrupted saves.

[slint-renderers]: https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backend_winit/
[slint-license]: https://github.com/slint-ui/slint/blob/372cf0ee5577c3dfec309a45e7b778ba4e81b734/LICENSE.md
[tabler-license]: https://github.com/tabler/tabler-icons/blob/main/LICENSE
[directwrite]: https://learn.microsoft.com/en-us/windows/win32/directwrite/glyphs-and-glyph-runs
[gamebar-limits]: https://learn.microsoft.com/en-us/xbox/game-bar/known-issues
[gamebar-ipc]: https://learn.microsoft.com/en-us/xbox/game-bar/guide/communicating-apps
