# Installation

## Windows 11 x64

Desktop mode works with ordinary windows and
borderless games. For fullscreen games, try [Xbox Game Bar](#fullscreen-with-game-bar).

### Install a release

1. Download `crosshair-rs-VERSION-windows-x64-setup.exe` from [Releases](https://github.com/ohne-b/crosshair-rs/releases) and open it normally.
2. Choose your components. **Xbox Game Bar widget** is selected by default.
   Clear it for a desktop-only install. The desktop shortcut and launch at sign-in are optional.
3. Keep `%LOCALAPPDATA%\Programs\crosshair-rs` or choose a new or empty local
   folder that only you and administrators can change.
4. Select **Install**, then open **crosshair-rs** from Start.

Setup includes the widget and runtime, so it works offline. The widget needs
administrator approval from the same account. A personal desktop-only install
needs no elevation. Upgrading a shared installation may still require approval.

> [!NOTE]
> Windows may show **Unknown publisher** because setup has no Authenticode
> signature. The in-app updater checks the project's own signature before running setup.

<details>
<summary>Move the app or upgrade from WindowsApps</summary>

Run setup again. **Choose Install Location** shows the current folder.
Keep it to upgrade in place or pick a new or empty folder to move the app.
Moving an all-users install makes it personal. Setup asks first because other
accounts lose access to the app. Each account keeps its library.

For the old WindowsApps package, save your work, choose **Quit** in the tray
and run desktop setup once. Setup copies your library, assets and backups
before removing the old package. A conflict stops migration and keeps both copies.

**crosshair-rs Preview** has separate settings. Use a [backup](data-and-privacy.md#back-up-and-restore)
to move a library between versions.

</details>

Building from source? See [Development](CONTRIBUTING.md#development).

## Linux x64

Use **KDE Plasma on Wayland** or a **composited X11 desktop**. On Wayland,
the compositor must offer Layer Shell. GNOME Wayland lacks this interface.
Fullscreen games and nested Gamescope sessions can behave differently from
desktop windows. Try borderless mode if a game covers the crosshair.

Choose one file from a release that includes Linux builds.

- **AppImage** — Keep the file in a writable folder, mark it executable in
  Properties and open it. If you move it, turn launch at sign-in off and on
  to register the new path.
- **Debian or Ubuntu** — Open the `.deb` with the system package installer
  and launch Crosshair-RS from the applications menu.

Closing the editor leaves the overlay running. Quit from the tray or reopen
the editor and quit from Settings. For source builds see
[Linux development](CONTRIBUTING.md#linux-development).

### Game controls

X11 uses passive XInput events. On Wayland, record a shortcut with the editor
focused. To use keyboard and mouse controls while a game has focus, choose
**Settings → General → Enable game controls** and approve the system prompt.
The reader needs a local seat, systemd-logind and a desktop authorization agent.
Disconnect in Settings to revoke access. Enable it again after restarting,
locking the session, sleeping or disconnecting an input device.

The Debian package installs the reader. A portable AppImage cannot authorize
code from its writable mount. To use this feature with an AppImage, an
administrator must first install the matching system component. From a
verified release, extract the AppImage with `--appimage-extract`. Install
`crosshair-engine` and `libSDL3.so.0` from `squashfs-root/usr/lib/crosshair-rs/`
in `/usr/local/lib/crosshair-rs/`. Keep the directory and files root-owned
and writable only by root. Update or remove those two files separately.
The editor and overlay always run as your desktop user. See [input privacy](data-and-privacy.md#what-stays-local).

### App filters

In **Settings → Visibility & Profiles**, choose a [visibility rule](usage.md#show-only-in-certain-apps).
For selected apps and game detection exceptions, enter the application's
exact ID on Wayland or window class on X11.

For Plasma, enable **Crosshair-RS** under
**System Settings → Window Management → KWin Scripts**, then switch to the
game. The Debian package includes the script. AppImage users can install it
from **Visibility & Profiles**. A filter with unknown focus hides the overlay
until the desktop identifies the focused app.

## Fullscreen with Game Bar

1. In **Settings → Display**, choose **Game Bar** and click **Open widget**.
2. Press <kbd>Win</kbd> + <kbd>G</kbd> if the toolbar is hidden. Find **crosshair-rs**
   under **Widgets**, pin it on the target display and turn on **Enable click-through**.
3. Press <kbd>Win</kbd> + <kbd>G</kbd> again. When the editor says **Ready to switch to Game Bar**,
   select **Use Game Bar**. Choose **Desktop** to switch back. The widget can stay pinned.

**Missing widget?** Quit from the tray and rerun setup with **Xbox Game Bar widget**
selected. Clearing it removes your widget and keeps your library. Updates remember your choice.

Some games and anti-cheat systems block overlays. Game Bar can also have trouble
with Vulkan or OpenGL fullscreen. Try borderless mode if the widget stays hidden.
Crosshair-RS never injects code into games or bypasses these restrictions.

## Updates

Open **Settings → Updates**, check for updates and choose **Download**.
After verification, select **Install and restart** and approve any system prompt.
The editor and overlay close during setup. Updates keep your folder and settings.

- **Automatic checks** can be turned off. You always start downloads and installs yourself.
- **Include prereleases** adds alpha, beta and release candidates. Turning it off
  keeps your installed version. Check again to see available stable updates.

On Linux, the updater replaces the writable AppImage in its current location
or asks the package manager to upgrade the installed Debian package.
If authorization is unavailable or the image is read-only, download the
matching file manually. Preview and source builds cannot install release updates.

## Uninstall

On Linux, disable launch at sign-in, quit, then delete the AppImage or
remove the Debian package with your package manager. Remove any KWin script
or input component you installed manually. Your library remains in
[the data folder](data-and-privacy.md).

### Windows

Choose **Settings → General → Installation → Uninstall…** in the editor or
remove **crosshair-rs** from **Windows Settings → Apps → Installed apps**.
This removes the app, your widget, temporary transfers and downloaded updates.
Windows may list the widget separately.

> [!WARNING]
> Leave **Delete my crosshairs and settings** unchecked to keep your library.
> Checking it permanently removes your profiles, settings, images and local backups
> along with your crosshairs. [Export a backup](data-and-privacy.md#back-up-and-restore) first.

If cleanup stops after the app is removed, run the same setup EXE with
`/UNINSTALL`. The wizard remembers your choice about saved data.
