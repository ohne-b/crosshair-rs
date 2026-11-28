# Installation

Requires Windows 11, x64. Xbox Game Bar is needed only for Game Bar display mode.

## Install a release

1. Download `crosshair-rs-VERSION-windows-x64-setup.exe` from [Releases](https://github.com/ohne-b/crosshair-rs/releases).
2. Run setup and choose an installation folder. The default is `C:\Program Files\crosshair-rs`. To use another drive, choose an empty folder under an existing location where only administrators can change installed files.
3. Leave **Game Bar support** selected to install the fullscreen widget for your Windows account. The widget needs administrator approval from that same account. If you use another account's administrator credentials, clear this option to install the desktop app. Choose your shortcut and sign-in preferences.
4. Approve the Windows installation prompts, then open **crosshair-rs** from Start.

Setup includes the widget and its runtime dependency, so installation works
offline. The desktop app is available to everyone on the computer. Each Windows
account has its own crosshairs and settings. Windows shows an unknown publisher
because setup has no Authenticode signature. The in-app updater verifies the
project's release signature before running setup.

To upgrade from the older WindowsApps installation, save your edits, choose
**Quit** from the tray and run the new desktop setup once. Setup copies the
current account's saved library, assets and backups before removing its old
package. A conflict keeps both copies and stops migration. Future desktop
upgrades reuse the selected folder. Preview installs use separate settings and
appear as **crosshair-rs Preview**.

For a source build, see [Contributing](CONTRIBUTING.md#development).

## Fullscreen with Game Bar

1. In **Settings > Display**, choose **Game Bar**. If you skipped the widget during
   installation, quit crosshair-rs from the tray and rerun the same setup with **Game Bar support** selected. Clearing the option removes this account's widget and keeps your saved crosshairs. App updates remember your choice.
2. Click **Open widget**. If the toolbar is hidden, press **Win+G**. You can
   also open **crosshair-rs** (or **crosshair-rs Preview**) from **Widgets**.
   Pin it on your target display and turn on **Enable click-through**.
3. Press **Win+G** again. When the editor shows **Ready to switch to Game Bar**,
   click **Use Game Bar**. To switch back, choose **Desktop** in Display mode.
   You can leave the widget pinned for next time.

Desktop mode covers normal windows and borderless games. Fullscreen support
depends on Game Bar and the game; Vulkan/OpenGL fullscreen can be restricted.
Games and anti-cheat systems may block overlays. crosshair-rs does not inject
into games or bypass those restrictions.

## Updates

Open **Settings > Updates**, check for updates, then choose **Download**.
After verification, choose **Install and restart** and approve the Windows prompt.
The overlay and editor close during installation. Your settings are retained.

Checks use the latest stable release by default. Enable **Include prereleases**
to also receive alpha, beta and release-candidate versions. Their full version
names appear in the updater. Turning it off never downgrades your installation;
check again to see the available stable version. Automatic checks can be disabled
in Settings; downloads and installation always require your action.

## Uninstall

In crosshair-rs, open **Settings > General > Installation** and choose **Uninstall…**. You can also
open Windows **Settings > Apps > Installed apps**, find **crosshair-rs**, and choose
**Uninstall**. Windows may also list the Game Bar widget separately. Uninstalling
**crosshair-rs** removes the desktop app and this account's widget. Leave
**Delete my crosshairs and settings** unchecked to
keep your library for a later reinstall. Setup clears temporary transfers and
downloaded updates either way. Check the box to delete this account's
crosshairs, profiles, settings, imported images and local backups permanently.
[Export a backup](data-and-privacy.md) first if you want a copy elsewhere.

If cleanup is interrupted after the desktop app has been removed, run the same
setup EXE with `/UNINSTALL` to finish. The wizard remembers the data choice
you made before the interruption.
