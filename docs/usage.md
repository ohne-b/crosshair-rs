# Editor and shortcuts

[Crosshairs](#crosshairs) · [Sharing](#import-and-share) · [Shortcuts](#shortcuts) · [Animations](#animations) · [Startup](#closing-and-startup)

## Crosshairs

In **Crosshairs → Browse**, select a built-in design to try it until you quit.
Use the bookmark to save an editable copy. In **Saved**, click a design to use
it, double-click to edit it or choose **New** to start from scratch.

Profiles share the same library. **Duplicate** a crosshair before editing if
you want a separate version. Switch profiles in the header and manage them in
**Settings → Visibility & Profiles**. Each profile has its own shortcuts,
scale and position.

### Edit a design

Add a crosshair, shape, image or drawing from the bottom toolbar. For an image,
drop a file on the **Image** popover or choose **Browse files**.

| To change… | In Designer |
| --- | --- |
| Layer order or visibility | Drag a layer in the list or click its eye. Backspace deletes selected layers outside text fields. |
| Size | Drag a corner. Shapes keep the opposite corner fixed. Hold Shift to keep proportions. |
| Gap | Drag a crosshair corner outward to open the gap without changing the arms. On a dot alone, this changes its diameter. |
| Exact values or colors | Type a number or drag the field sideways. Select a swatch for the palette and HSV controls, or edit hex and opacity directly. |
| Canvas view | Scroll to zoom and hold the middle button to pan. At 100% each pixel matches a screen pixel. At 800% the pixel grid appears. |

Choose **Preview** beside **Use** in the Designer toolbar to see your crosshair
at actual size against a CS2 map, a solid color or a checkerboard. **Open screenshot**
accepts a PNG or JPEG up to 8 MiB and 16 megapixels. Drag or scroll to move or
zoom the background. Open the same menu to switch backgrounds. Use the reset
arrow to fit the image again or **X** to return to your previous editing view.

Zoom only changes your view. Set the monitor, position and output scale under
**Settings → Display**. **Center crosshair** resets both offsets and keeps the scale.
The finished design must fit within 1024 × 1024 pixels including blur and outlines.

Edits preview immediately. Undo reverses one gesture or stroke at a time.
Press <kbd>Ctrl</kbd> + <kbd>S</kbd> to save. Closing or switching documents
offers **Save**, **Discard** or **Cancel**. If the connection drops, your draft
stays open. Reconnect and save it yourself.

## Import and share

Choose **Saved → Import** or **Designer → File → Import**. Drop a `.json` or
`.crosshair` file on the popover, choose **Browse files** or use **Paste crosshair code**.
Check the preview, edit the name if needed and choose **Import**.

**Export all** keeps the Linux title bar preference on each device. Restoring a
backup leaves the destination's title bar unchanged. Use the same app version
on both devices for Linux app filters and mouse movement bindings.

**Share** uses the current draft, including unsaved edits.

| Format | What you get |
| --- | --- |
| Editable preset (`.json`) | Layers and animations you can edit again. |
| PNG | A transparent image of the design at rest. |
| SVG | Vector shapes and text paths, embedded images and raster outlines. Blur and sampling can vary. Use PNG if the SVG exceeds 16 MiB. |
| Copy Crosshair-RS code | An offline `CRS1-` code with editable layers and animations. Use an editable preset file for images or large designs. |
| CS2 or VALORANT code | A static design to paste into the game. Scope settings and animations stay in the editor. If conversion fails, the editor explains what to change. |

Imported game codes become editable layers. VALORANT uses the primary profile.
CS2 pixel codes keep their original dimensions. Older CS:GO codes use a 1080p
reference. CS2's top-left outline becomes a thin outline on all sides.

## Shortcuts

> [!IMPORTANT]
> Shortcuts work everywhere, even while typing. The focused app still receives the input.

Open **Keybinds** and select a cell in the monitor or gamepad column. Press a key,
mouse button or controller button, squeeze a trigger or move a stick. Controller
bindings work on any supported gamepad, even if you connect it after closing the editor.

- **New** creates a shortcut to a saved crosshair. Pick the design, then record the input.
- **Escape** cancels recording. **Backspace** while recording or **×** clears one assignment.
  The trash button removes the whole shortcut.
- **Global toggle** defaults to **Shift+Alt+Z** on a US layout. It controls the
  same switch as the header and tray. Clearing the shortcut leaves the switch alone.
- **Open editor** opens the editor or brings its window forward.
- **Cycle favorites** has separate left and right shortcuts for the previous
  and next starred crosshair. They wrap around in the library's manual order.
  Star a design in **Saved** to include it.
- **Hold to hide** starts unbound. Assign your map key to hide the crosshair
  until you release it. This takes priority over Aim.

### Aim

**Aim** defaults to right mouse and **No action**. Choose what happens in **Keybinds**.

| Action | Result |
| --- | --- |
| Hide or show crosshair (Hold) | Hide while aiming or show only while aiming. |
| Toggle crosshair (Press) | Switch the overlay on or off. |
| Show saved crosshair (Hold) | Pick a design, such as a small dot. Release Aim to return to your latest selection, including Browse. |
| Toggle saved crosshair (Press) | Switch between the chosen design and your current one. Selecting another crosshair clears the toggle. |

Click the thumbnail to change the saved target. Cancel keeps the previous choice.
When the master switch is off, the overlay stays hidden. If you turn it on
while holding a trigger, release and press again.

### Show only in certain apps

In **Settings → Visibility & Profiles**, set **Crosshair visibility** to
**Show only in selected apps**. On Windows, use **Add app** to pick a running
game or browse to its `.exe`. Pick the game itself if it has a separate
launcher. On Linux, enter the app ID or X11 window class.

**Hide in selected apps** reverses the rule. **Show everywhere** keeps the list
but turns filtering off. A nonempty filter hides the crosshair if Windows
can't identify the focused app. The rule covers both display modes and all
profiles. Shortcuts stay global.

On Windows, open **Settings → Visibility & Profiles** and turn on
**Hide while cursor is visible** to hide the crosshair when the system pointer
appears. This works even with **Show everywhere**. Games that draw their own
pointer may leave the crosshair visible.

### Switch profiles automatically

Open **Settings → Visibility & Profiles**. Under **Automatic profiles**, add
a game and choose its profile. You can use the same profile for several games.
To edit a game’s shortcuts, select its assigned profile in the title bar
and open **Keybinds**.

While a matching game has focus, its assigned profile supplies the crosshair,
position, scale and shortcuts. Switching away brings back the
profile selected in the title bar. The monitor, display mode and visibility
rules stay the same. Removing a game from this list keeps its profile.

## Animations

1. Select one layer in **Designer** and open **Animate** in the inspector.
2. Choose **Fire**, enable it and set **Activation** to **Hold**.
3. Increase the animated gap. Hold **Fire** in the preview to see the gap open
   over 150 ms, then release to see it return. **Stop** ends the preview.
4. Save the design. Left mouse now plays the effect, even with the editor closed.

**Design** sets the base values. Each trigger changes only the properties you
edit in its tab. Reset a property to follow the base again. Disable an effect
to keep its settings or choose **Remove animation** to delete it.

| Trigger | Default input | Behavior |
| --- | --- | --- |
| Aim | Right mouse | Can animate even with **No action** selected. |
| Fire | Left mouse | Plays the firing effect. |
| Movement | W/A/S/D | Accepts keys, mouse buttons and controller inputs. Stays active until the last direction is released. Preview with **Move**. |
| Reload | R | Resets all effects, including paused ones. Release held triggers before starting again. |

Change these inputs in **Keybinds** for each profile. To use a stick, select a
controller cell under a movement direction and move the stick. Existing bindings
take priority over conflicting defaults. Effects follow your inputs, independent
of in-game speed, recoil or ammunition.

<details>
<summary>Timing and overlapping effects</summary>

- **Hold** can return smoothly, reset instantly or pause on release. Hold again to resume.
- **Press** plays once. **Repeat** loops while held or toggles looping on each press.
- **Back and forth** includes the return trip. **Delay** applies once at the start.
  Set **Duration** to **0 ms** for an instant change after the delay.
- Numeric changes add up. A base gap of 4 with Movement set to 7 and Fire set
  to 6 reaches 9 together. Colors blend in order from Movement to Aim to Fire.

</details>

## Editor theme

Choose **Default**, **OhneB** or **OLED** in **Settings → General → Theme**.
Windows contrast themes take priority. Your crosshair colors stay the same.

### Linux window controls

The editor puts window controls in its header. To use your desktop's buttons
and window menu, turn on **Settings → General → Use system title bar**.

On Wayland, the integrated header has rounded corners when **Hardware
acceleration** is on. Reopen the editor after changing acceleration.
Software rendering on Wayland uses square corners.

<details>
<summary>Compare title bars on KDE Plasma</summary>

| Integrated | System |
| --- | --- |
| ![Window controls beside the profile picker](images/linux-integrated-title-bar.png) | ![KDE controls above the editor](images/linux-system-title-bar.png) |

</details>

## Discord Rich Presence

**Settings → General → Show activity on Discord** is on by default. **Simple**
shows overlay visibility and **Quote** shows a fixed quote. Discord desktop
needs Activity Sharing enabled. [See what gets shared](data-and-privacy.md#network-and-input).

## Closing and startup

Closing the editor leaves the overlay running. Use **Open menu** in the tray
to return or **Quit** to stop both.

**Settings → General → Launch at sign-in** starts only the installed overlay.
It starts off by default. If Windows disables it, go to **Windows Settings → Apps → Startup**.
**Unavailable** means the app couldn't read that setting.
