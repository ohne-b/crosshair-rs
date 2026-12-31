# Data and privacy

Each desktop account has its own library. Open **Settings → Data → Open folder**
to find yours. Installing on another drive leaves your data in place.

Linux stores the library in `$XDG_DATA_HOME/crosshair-rs` (normally
`~/.local/share/crosshair-rs`). Preview and source builds use the `preview`
and `source` subdirectories.

| Windows build | Data folder |
| --- | --- |
| Installed | `%LOCALAPPDATA%\crosshair-rs\Desktop` |
| Preview | `%LOCALAPPDATA%\crosshair-rs\Desktop.Preview` |
| Source | `%LOCALAPPDATA%\crosshair-rs` |

`state.json` holds the library and settings. `state.backup.json` keeps the
previous save. Reopening an unchanged library leaves that backup intact.

- `assets` contains imported images. `backups` holds recovery copies.
- `staging` holds temporary imports. `updates` holds downloaded installers.
- The Game Bar widget receives pixels from the engine and keeps temporary
  state in its own package folder.

Preview backgrounds stay in editor memory. Screenshots opened through Preview
stay out of the asset library and exports. Crosshair-RS codes are generated
and decoded locally. They include the design name, hidden layers and text.

## Back up and restore

In **Settings → Data**, choose the action that matches what you want to keep.

| Action | Result |
| --- | --- |
| Export all | Saves a portable backup. Pick a location outside the app's data folder. |
| Import | Adds crosshairs or profiles to your library. |
| Replace all | Backs up the current collection, then restores a full export over it. |
| Reset all app data… | Saves a recovery copy and restores defaults. |

> [!IMPORTANT]
> Keep backups private. They can include names, images, app filters and profile assignments.
> Quit from the tray before copying or editing the data folder manually.

Updates and [ordinary uninstalls](installation.md#uninstall) keep your data.
Choosing to delete it removes local backups for that installation and account.
Other accounts and files exported elsewhere are unaffected.

## Network and input

Crosshair-RS has no accounts, cloud sync or telemetry.

| Feature | What leaves the app |
| --- | --- |
| Updates | Automatic and manual checks contact GitHub. Disable automatic checks in Settings. Downloads need your approval. |
| Sharing | Game codes convert locally. Opening a showcase import link lets the editor download the preset from Discord's attachment CDN. External links open in your browser. |
| Discord Rich Presence | The local Discord client receives overlay visibility or a fixed Soldier: 76 quote, the logo and links to the project website and community invite. Discord's Activity Sharing settings control who sees it. |
| Game Bar | Setup includes the widget and runtime. Xbox Game Bar has its own Microsoft privacy settings. |

**Discord activity is on by default.** Turn it off under **Settings → General →
Show activity on Discord** or quit from the tray to clear it. Closing the editor
keeps it running. Presence never includes designs, personal names, profiles or inputs.

### What stays local

- **Shortcuts** work globally. The engine tracks keys, mouse buttons and configured
  gamepad controls without keeping input history. A binding identifies a control
  and works across mapped gamepads.
- **App filters and automatic profiles** use focus monitoring only when a
  visibility rule or profile assignment needs to identify the focused app.
  On Windows the engine checks the executable path for game detection, then
  keeps only the filename and detection result in memory. X11 uses the window
  class and Plasma uses the active class from the KWin script. On Wayland
  desktops using the foreign toplevel protocol, the engine maps open window
  handles to app IDs until they close or monitoring stops. It stores no titles
  or focus history.
- **Wayland game controls** are optional. The system reader opens local input
  devices read-only, drops administrator privileges and filters for configured
  keys, modifiers, mouse buttons and wheel events. It sends transitions to the
  engine without recording them. Recording a new binding uses the focused
  editor. [Disconnect or remove the reader](installation.md#game-controls).
- **Add app on Windows** reads icons from running executables. Only selected filenames are
  saved. Full backups include them. Shared profiles, presets and Discord activity omit them.
