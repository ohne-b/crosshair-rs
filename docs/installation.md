# Installation

Requires Windows 11, x64. Xbox Game Bar is needed only for Game Bar display mode.

## Install a release

1. Download `crosshair-rs-VERSION-windows-x64-setup.exe` from [Releases](https://github.com/ohne-b/crosshair-rs/releases).
2. Run setup and choose an installation folder. The default is `C:\Program Files\crosshair-rs`. To use another drive, choose an empty folder under an existing location where only administrators can change installed files.
3. Choose whether to create a desktop shortcut and launch the overlay at Windows sign-in. Approve the Windows installation prompt, then open **crosshair-rs** from Start.

Setup installs the desktop app for everyone on the computer. Each Windows account
has its own crosshairs and settings. The optional Game Bar component downloads
when you request it in Settings. The setup EXEs are unsigned by Windows. In-app
downloads verify the project's release signature before running setup.

To upgrade from the older WindowsApps installation, save your edits, choose
**Quit** from the tray and run the new desktop setup once. Setup copies the
current account's saved library, assets and backups before removing its old
package. A conflict keeps both copies and stops migration. Future desktop
upgrades reuse the selected folder. Preview installs use separate settings and
appear as **crosshair-rs Preview**.

For a source build, see [Contributing](CONTRIBUTING.md#development).

## Fullscreen with Game Bar

1. In **Settings > Display**, choose **Game Bar**. If the widget needs setup,
   choose **Install Game Bar support** and approve its setup. Desktop stays active while the widget installs.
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

Open **Settings > Apps > Installed apps**, find **crosshair-rs**, and choose
**Uninstall**. The wizard removes the desktop application and this account's
Game Bar component. Leave **Delete my crosshairs and settings** unchecked to
keep your library for a later reinstall. Check it to delete this account's
crosshairs, profiles, settings, imported images and local backups permanently.
[Export a backup](data-and-privacy.md) first if you want a copy elsewhere.

If cleanup is interrupted after the desktop app has been removed, run the same
setup EXE with `/UNINSTALL` to finish.
