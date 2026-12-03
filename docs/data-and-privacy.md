# Data and privacy

crosshair-rs stores crosshairs, profiles, shortcuts and settings locally for each Windows account.
Open **Settings > Data > Open folder** to see the folder this copy uses.

The installed app keeps its library in `%LOCALAPPDATA%\crosshair-rs\Desktop`,
even if you install the program on another drive. Windows supplies the location
of Local AppData. Preview uses `Desktop.Preview`. Running from source uses
`%LOCALAPPDATA%\crosshair-rs` directly.

`state.json` holds your library and settings. Imported images live in `assets`.
The app keeps the previous saved snapshot in `state.backup.json`. Reopening
an unchanged library preserves that snapshot. Replacing a collection makes
a full backup in `backups`. Temporary import files use `staging`,
and downloaded installers use `updates`. The Game Bar widget reads the overlay
from the engine and uses its Windows package folder for temporary widget state.

## Back up and restore

Use **Settings > Data > Export all** to save a backup outside the app's data folder.
Use **Import** to add crosshairs or profiles. **Replace all** restores an all-data
export over the current collection and settings.

**Reset all app data…** saves a recovery copy, then replaces your crosshairs,
profiles, shortcuts and settings with the defaults.

Updates and default uninstalls keep your data. To remove local data, select
**Delete my crosshairs and settings** during uninstall. This clears the current
account's data for this installation, including its local backups. Other users
keep their own libraries. Files you exported elsewhere stay where you saved them.
Quit through the tray before copying or editing the data folder. Keep backups
private because they can contain names and imported images.

## Network and input

There are no accounts, cloud sync or telemetry. Automatic update checks contact
GitHub and can be disabled in Settings. You can also check manually. Downloads
start only when requested. Game Bar support installs from the files included
in setup. Opening external links uses your browser.

Discord Rich Presence is optional and on by default. Disable it in Settings >
General > Show activity on Discord. When enabled, the engine
sends the overlay's visible/hidden status or the fixed Soldier: 76 quote to the
local Discord desktop client, which shares it according to your Discord Activity
Sharing settings. It includes the app logo and the Free Download and Join Discord links.
Crosshair names, designs, profiles and input are never sent. There are no image
uploads, accounts, tokens or additional network services in this integration.

The app filter defaults to **Show everywhere**. In this mode the engine does not
watch foreground apps. A nonempty app filter reads the focused executable name
when Windows reports a focus change. The engine keeps only the current name in
memory. It does not record window titles, executable paths or focus history.
Opening **Add app** reads icons from the running apps’ executables. Only the
filenames you select are saved.
Full backups include the list of filenames you selected. Shared crosshairs,
shared profiles and Discord activity omit the list.

The engine observes keyboard, mouse and configured controller shortcuts globally.
Controller bindings store the control (such as the left trigger) and apply to
any mapped gamepad. The engine does not keep input history. Xbox Game Bar is a
separate Microsoft application with its own privacy settings.
