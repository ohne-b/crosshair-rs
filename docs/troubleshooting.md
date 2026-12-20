# Troubleshooting

Open **Help center** with the question mark in the sidebar. Its answers work offline.

## Overlay and shortcuts

| Problem | Try this |
| --- | --- |
| No crosshair | Check the header switch, selected design, monitor and offsets. Check [Aim](usage.md#aim), **Hold to hide** and [app filters](usage.md#show-only-in-certain-apps). |
| Missing in fullscreen | [Pin the Game Bar widget](installation.md#fullscreen-with-game-bar) and enable click-through. Try borderless mode if the game blocks it. |
| Crosshair changes while typing | Shortcuts are global. [Change or clear the binding](usage.md#shortcuts). |

## Unsaved work and recovery

> [!WARNING]
> If the editor disconnects, keep the draft open. Reconnect and retry saving.
> If the saved design changed, choose **Export draft** to keep a copy.
> **Replace saved design** overwrites the version in your library.

- **Data already in use** — Quit Crosshair-RS in the other Windows session.
  Leave the lock file in place.
- **Damaged settings** — Keep a copy of the [data folder](data-and-privacy.md)
  before resetting or replacing files. Try **Restore backup**.
- **Update failed** — Open the information icon for details. Keep the current
  installation and retry or download a fresh [release installer](installation.md#install-a-release).
  Never bypass signature or identity checks.

## Optional diagnostics

1. While the issue is happening, open **Help center → Diagnostics → View diagnostic information**.
2. Review the Windows, hardware, display and overlay details before selecting **Copy to clipboard**.
3. Close and reopen the report for a fresh snapshot.

The app never saves or uploads the report. Leaving Diagnostics clears the preview.
Copied text stays on your clipboard until you replace it.

## Report a bug

[Open an issue](https://github.com/ohne-b/crosshair-rs/issues) with your app version,
Windows build, display mode and steps to reproduce the problem. Remove names,
private paths and images from anything you share.

- For game issues, include the game and its window or fullscreen mode.
- For stutters or freezes, include the action, layer count, image dimensions,
  canvas zoom and Windows scaling.
