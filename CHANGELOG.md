# Changelog

## [v0.11.0-rc.1](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.11.0-rc.1) 2026-12-29

- feat: Run CrosshairRS on Linux with native support for KDE Plasma on Wayland and composited X11. ([#119](https://github.com/ohne-b/crosshair-rs/pull/119))
- perf: Update library thumbnails in place when you edit a preset. ([#132](https://github.com/ohne-b/crosshair-rs/pull/132))
- perf: Avoid copying unchanged freehand strokes when editing layer properties. ([#131](https://github.com/ohne-b/crosshair-rs/pull/131))
- perf: Limit rendering work for layer effects to the area around each shape. ([#128](https://github.com/ohne-b/crosshair-rs/pull/128))
- fix: Keep CrosshairRS sharing codes out of game-specific exports. ([#134](https://github.com/ohne-b/crosshair-rs/pull/134))
- fix: End animations at the exact target value. ([#143](https://github.com/ohne-b/crosshair-rs/pull/143))
- fix: Keep Windows input suspended until every reason for suspension clears. ([#146](https://github.com/ohne-b/crosshair-rs/pull/146))
- fix: Prevent edits during shutdown when an earlier save fails. ([#140](https://github.com/ohne-b/crosshair-rs/pull/140))
- fix: Reject an import if its contents changed after preview. ([#137](https://github.com/ohne-b/crosshair-rs/pull/137))
- fix: Restore the same backup that passed validation, even if the source file changes. ([#138](https://github.com/ohne-b/crosshair-rs/pull/138))
- fix: Allow large portable backups whose embedded image metadata fits the library size limit. ([#147](https://github.com/ohne-b/crosshair-rs/pull/147))
- fix: Recover libraries that have reached the image limit. ([#148](https://github.com/ohne-b/crosshair-rs/pull/148))
- fix: Keep damaged Windows update records for recovery without blocking startup. ([#144](https://github.com/ohne-b/crosshair-rs/pull/144))

## [v0.10.0](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.10.0) 2026-12-21

- feat: Preview your crosshair at actual size on four CS2 maps, a solid color, a checkerboard or your own screenshot. ([#118](https://github.com/ohne-b/crosshair-rs/pull/118))
- feat: Share editable crosshairs offline with a `CRS1-` code that preserves layers and animations. ([#118](https://github.com/ohne-b/crosshair-rs/pull/118))
- feat: Try Counter-Strike and VALORANT player crosshairs in Browse and save your favorites for editing. ([#113](https://github.com/ohne-b/crosshair-rs/pull/113))
- fix: Keep the Browse sidebar highlight centered and category counts inside it. ([#117](https://github.com/ohne-b/crosshair-rs/pull/117))
- feat: Compare active crosshair poses side by side in Discord showcase previews. ([#112](https://github.com/ohne-b/crosshair-rs/pull/112))
- fix: Keep Windows update checks working when a release includes additional platforms or metadata. ([#121](https://github.com/ohne-b/crosshair-rs/pull/121))

## [v0.9.0](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.9.0) 2026-12-19

- feat: Preview and rename crosshairs before importing them from files, CS2 or VALORANT codes, or Discord showcase posts. Discord sends the launch button in a private reply. ([#106](https://github.com/ohne-b/crosshair-rs/pull/106), [#108](https://github.com/ohne-b/crosshair-rs/pull/108))
- feat: Turn on **Hardware acceleration** in Settings and reopen the editor to use the GPU. The editor falls back to software rendering when acceleration is unavailable. ([#96](https://github.com/ohne-b/crosshair-rs/pull/96))
- feat: Choose the **OhneB** or **OLED** theme in Settings. ([#92](https://github.com/ohne-b/crosshair-rs/pull/92))
- feat: Find answers in the offline **Help Center** and review local diagnostics before sharing them. The app does not save or upload the report. ([#88](https://github.com/ohne-b/crosshair-rs/pull/88), [#93](https://github.com/ohne-b/crosshair-rs/pull/93), [#94](https://github.com/ohne-b/crosshair-rs/pull/94), [#97](https://github.com/ohne-b/crosshair-rs/pull/97))
- feat: See a check mark after copying diagnostics or duplicating selected layers. ([#97](https://github.com/ohne-b/crosshair-rs/pull/97))
- fix: Keep large crosshair previews responsive while resizing at low zoom, and keep animation previews closer to their intended speed. ([#109](https://github.com/ohne-b/crosshair-rs/pull/109), [#100](https://github.com/ohne-b/crosshair-rs/pull/100))
- fix: Prevent Windows file dialogs from stalling when importing or exporting. ([#105](https://github.com/ohne-b/crosshair-rs/pull/105))
- feat: Share and copy compatible game codes on Discord. Showcase posts include clearer previews and more reliable preset attachments. ([#102](https://github.com/ohne-b/crosshair-rs/pull/102), [#103](https://github.com/ohne-b/crosshair-rs/pull/103), [#104](https://github.com/ohne-b/crosshair-rs/pull/104))
- feat: The Discord bot can post Clipp-RS and Crosshair-RS installers in the same downloads channel. ([#98](https://github.com/ohne-b/crosshair-rs/pull/98))
- feat: Try the crosshair editor in your browser on the project website. ([#87](https://github.com/ohne-b/crosshair-rs/pull/87))

## [v0.9.0-rc.2](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.9.0-rc.2) 2026-12-19

- fix: Keep the editor preview responsive while resizing large crosshairs at low zoom. ([#109](https://github.com/ohne-b/crosshair-rs/pull/109))
- fix: The Discord showcase bot now uses the preset link from your click when available and refreshes it when needed. ([#108](https://github.com/ohne-b/crosshair-rs/pull/108))

## [v0.9.0-rc.1](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.9.0-rc.1) 2026-12-19

- feat: Preview and rename a crosshair before importing it from a file or game code. ([#106](https://github.com/ohne-b/crosshair-rs/pull/106))
- feat: Open a preset from a new Discord showcase post with **Try in Crosshair-RS**. Only you see the reply with the launch button. ([#106](https://github.com/ohne-b/crosshair-rs/pull/106))
- fix: Prevent Windows file dialogs from getting stuck on “Working on it” when importing or exporting. ([#105](https://github.com/ohne-b/crosshair-rs/pull/105))
- feat: Share CS2 and VALORANT codes with `/showcase` and copy compatible game codes directly from posts. ([#102](https://github.com/ohne-b/crosshair-rs/pull/102))
- fix: Send the showcase preview and preset file together reliably. ([#103](https://github.com/ohne-b/crosshair-rs/pull/103))
- fix: Align Discord previews with the editor’s pixel grid so small crosshairs are easier to see. ([#104](https://github.com/ohne-b/crosshair-rs/pull/104))

## [v0.8.0-rc.2](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.8.0-rc.2) 2026-12-18

- feat: Turn on **Hardware acceleration** in Settings and reopen the editor to use the GPU. The editor falls back to software rendering if acceleration is unavailable. ([#96](https://github.com/ohne-b/crosshair-rs/pull/96))
- fix: Read the full report in **Help Center → Diagnostics** without text getting cut off. ([#97](https://github.com/ohne-b/crosshair-rs/pull/97))
- feat: See a check mark after copying diagnostics or duplicating selected layers. ([#97](https://github.com/ohne-b/crosshair-rs/pull/97))
- feat: The Discord bot can now post Clipp-RS and Crosshair-RS installers in the same downloads channel. ([#98](https://github.com/ohne-b/crosshair-rs/pull/98))
- fix: Keep animation previews closer to their intended speed by accounting for frame rendering time. ([#100](https://github.com/ohne-b/crosshair-rs/pull/100))

## [v0.8.0-rc.1](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.8.0-rc.1) 2026-12-17

- feat: Choose the **OhneB** or **OLED** theme in Settings. ([#92](https://github.com/ohne-b/crosshair-rs/pull/92))
- feat: Find answers offline in the new **Help Center**. The Discord link stays visible as you scroll. ([#93](https://github.com/ohne-b/crosshair-rs/pull/93), [#94](https://github.com/ohne-b/crosshair-rs/pull/94))
- feat: Open **Help Center → Diagnostics** to review your Windows, hardware, display and overlay details before sharing them. The app doesn’t save or upload the report. ([#88](https://github.com/ohne-b/crosshair-rs/pull/88), [#93](https://github.com/ohne-b/crosshair-rs/pull/93))

## [v0.7.1](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.7.1) 2026-12-12

- fix: Install and open crosshair-rs with UAC disabled or when using **Run as administrator**. ([#82](https://github.com/ohne-b/crosshair-rs/pull/82))
- fix: Skip the Game Bar installer when you clear **Xbox Game Bar widget**. Personal desktop-only installs need no administrator approval. ([#82](https://github.com/ohne-b/crosshair-rs/pull/82))
- fix: Keep new desktop shortcuts pointing to the correct folder after you customize them in Windows. ([#82](https://github.com/ohne-b/crosshair-rs/pull/82))

## [v0.7.0](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.7.0) 2026-12-05

- feat: Show the crosshair only in selected games and apps, or hide it in the apps you choose. The filter follows the focused app on Desktop and Game Bar. ([#69](https://github.com/ohne-b/crosshair-rs/pull/69))
- feat: Choose running apps or browse for an executable in **Settings → Display → Manage apps**. ([#71](https://github.com/ohne-b/crosshair-rs/pull/71))
- fix: Show keyboard focus and selection outlines on buttons in Windows high-contrast mode. ([#71](https://github.com/ohne-b/crosshair-rs/pull/71))
- fix: Keep icons sharp in the running-app picker. ([#74](https://github.com/ohne-b/crosshair-rs/pull/74))
- fix: Clear old controls when switching app filter modes. ([#79](https://github.com/ohne-b/crosshair-rs/pull/79))
- feat: Paste a CS2 or VALORANT crosshair code to preview the crosshair at rest and save it as an editable preset. ([#73](https://github.com/ohne-b/crosshair-rs/pull/73))
- feat: Copy a compatible design as a CS2 or VALORANT code from **Share**. ([#73](https://github.com/ohne-b/crosshair-rs/pull/73))
- feat: Open **File → Import** in Designer to browse for a crosshair file or paste a game code. ([#77](https://github.com/ohne-b/crosshair-rs/pull/77))
- fix: Keep the file and game code options together in the import menu. ([#77](https://github.com/ohne-b/crosshair-rs/pull/77))
- fix: Game code export errors now identify which part of the design needs to change. ([#77](https://github.com/ohne-b/crosshair-rs/pull/77))

## [v0.7.0-rc.4](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.7.0-rc.4) 2026-12-03

- feat: Choose **File → Import** in Designer to open a crosshair file or paste a CS2 or VALORANT code. ([#77](https://github.com/ohne-b/crosshair-rs/pull/77))
- fix: Reduce the gap between **Browse files** and **Paste crosshair code** in the import menu. ([#77](https://github.com/ohne-b/crosshair-rs/pull/77))
- fix: Game code export messages identify the dot shape, blur, line count or color that prevents export. ([#77](https://github.com/ohne-b/crosshair-rs/pull/77))

## [v0.7.0-rc.3](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.7.0-rc.3) 2026-12-03

- feat: Paste a CS2 or VALORANT crosshair code to preview the stationary crosshair and save an editable copy. ([#73](https://github.com/ohne-b/crosshair-rs/pull/73))
- feat: Copy a compatible design as a CS2 or VALORANT code from the editor’s **Share** menu. ([#73](https://github.com/ohne-b/crosshair-rs/pull/73))
- fix: The **Add app** picker loads Windows icons at their display size so they stay sharp. ([#74](https://github.com/ohne-b/crosshair-rs/pull/74))

## [v0.7.0-rc.2](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.7.0-rc.2) 2026-12-03

- feat: Open **Manage apps** in Display settings to change where the crosshair appears. Longer app lists now scroll inside the dialog. ([#71](https://github.com/ohne-b/crosshair-rs/pull/71))
- feat: **Add app** shows running apps with their Windows icons when available. ([#71](https://github.com/ohne-b/crosshair-rs/pull/71))
- fix: Buttons show an outline for keyboard focus or selection in Windows high-contrast mode. ([#71](https://github.com/ohne-b/crosshair-rs/pull/71))

## [v0.7.0-rc.1](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.7.0-rc.1) 2026-12-03

- feat: Choose which apps show the crosshair in **Settings > Display**. Pick a running app or browse for its executable. **Everywhere** turns filtering off and keeps your list. ([#69](https://github.com/ohne-b/crosshair-rs/pull/69))

## [v0.6.0](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.6.0) 2026-12-02

- feat: New desktop installs default to `%LOCALAPPDATA%\Programs\crosshair-rs` for the current Windows account. Choose the Game Bar widget, desktop shortcut and launch at sign-in during setup. ([#65](https://github.com/ohne-b/crosshair-rs/pull/65))
- feat: Run setup again to move the desktop app to another folder. In-app updates keep the current folder, including for existing installs in Program Files. An interrupted folder move can require a manual repair. ([#65](https://github.com/ohne-b/crosshair-rs/pull/65))
- docs: If a Game Bar update stops after the desktop app updates, rerun setup with the widget selected to finish. ([#65](https://github.com/ohne-b/crosshair-rs/pull/65))
- fix: Setup respects Windows startup restrictions when you reinstall. ([#65](https://github.com/ohne-b/crosshair-rs/pull/65))
- feat: Open the uninstall wizard from **Settings > General > Installation**. ([#60](https://github.com/ohne-b/crosshair-rs/pull/60))
- fix: The **Free Download** button in Discord Rich Presence opens the project website. ([#61](https://github.com/ohne-b/crosshair-rs/pull/61))
- feat: The Discord downloads post shows the stable version and any newer prerelease, with separate installer buttons. ([#63](https://github.com/ohne-b/crosshair-rs/pull/63), [#64](https://github.com/ohne-b/crosshair-rs/pull/64))
- docs: Refresh the README and website screenshots and add the Open Source Alternatives badge. ([#59](https://github.com/ohne-b/crosshair-rs/pull/59), [#67](https://github.com/ohne-b/crosshair-rs/pull/67))

## [v0.6.0-rc.1](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.6.0-rc.1) 2026-11-30

- feat: New desktop installs default to `%LOCALAPPDATA%\Programs\crosshair-rs` for the current Windows account. Choose the Game Bar widget, desktop shortcut and launch at sign-in during setup. ([#65](https://github.com/ohne-b/crosshair-rs/pull/65))
- feat: Run setup again to move the desktop app to another folder. In-app updates keep the current folder, including for existing installs in Program Files. An interrupted folder move can require a manual repair. ([#65](https://github.com/ohne-b/crosshair-rs/pull/65))
- docs: If a Game Bar update stops after the desktop app updates, rerun setup with the widget selected to finish. ([#65](https://github.com/ohne-b/crosshair-rs/pull/65))
- fix: Setup respects Windows startup restrictions when you reinstall. ([#65](https://github.com/ohne-b/crosshair-rs/pull/65))
- feat: Open the uninstall wizard from **Settings > General > Installation**. ([#60](https://github.com/ohne-b/crosshair-rs/pull/60))
- fix: The **Free Download** button in Discord Rich Presence opens the project website. ([#61](https://github.com/ohne-b/crosshair-rs/pull/61))
- feat: The Discord downloads post shows the stable version and any newer prerelease. ([#63](https://github.com/ohne-b/crosshair-rs/pull/63))
- fix: The Discord downloads post labels the two installer buttons **Download stable** and **Download prerelease**. ([#64](https://github.com/ohne-b/crosshair-rs/pull/64))

## [v0.5.0](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.5.0) 2026-11-28

- feat: To upgrade from v0.4.0, save your edits, choose **Quit** from the tray, then run the new setup EXE once. Setup brings over your saved crosshairs, settings, custom images and backups. ([#57](https://github.com/ohne-b/crosshair-rs/pull/57))
- feat: Choose the desktop app's installation folder, create a desktop shortcut and set whether crosshair-rs launches at Windows sign-in. ([#57](https://github.com/ohne-b/crosshair-rs/pull/57))
- feat: Add the optional Xbox Game Bar widget during setup, even offline. Run the same installer again to add or remove it later. ([#57](https://github.com/ohne-b/crosshair-rs/pull/57))
- feat: Future in-app updates verify and run the desktop installer, reuse the installation folder and keep your Game Bar choice. ([#57](https://github.com/ohne-b/crosshair-rs/pull/57))
- feat: Uninstall keeps your library by default. Select **Delete my crosshairs and settings** to remove this account's saved data and local backups. ([#57](https://github.com/ohne-b/crosshair-rs/pull/57))
- fix: Keep a recovery copy from the first save and preserve the previous snapshot when reopening an unchanged library. ([#57](https://github.com/ohne-b/crosshair-rs/pull/57))
- fix: Clarify that **Reset all app data** saves a recovery copy before replacing saved crosshairs, profiles, shortcuts and settings. ([#55](https://github.com/ohne-b/crosshair-rs/pull/55))
- fix: Keep the current scale when using **Center crosshair** to reset the X and Y offsets. ([#55](https://github.com/ohne-b/crosshair-rs/pull/55))

## [v0.4.0](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.4.0) 2026-11-24

- feat: Bind a controller button, trigger or stick direction alongside a keyboard or mouse shortcut for any action or saved crosshair. ([#47](https://github.com/ohne-b/crosshair-rs/pull/47))
- feat: See mouse bindings with a mouse icon. Clear either binding independently, or use the trash button to remove a saved shortcut. ([#47](https://github.com/ohne-b/crosshair-rs/pull/47))
- feat: Edit keyboard and controller Movement bindings in a shared four-direction grid. ([#49](https://github.com/ohne-b/crosshair-rs/pull/49))
- fix: Keep the clear button beside its Movement binding on hover or keyboard focus, with matching highlight heights. ([#49](https://github.com/ohne-b/crosshair-rs/pull/49))
- fix: Hide the star and trash buttons when the pointer leaves a saved crosshair after its favorite status changes. ([#49](https://github.com/ohne-b/crosshair-rs/pull/49))
- fix: Add spacing between entries in the profile picker and library sort menu. ([#49](https://github.com/ohne-b/crosshair-rs/pull/49))
- fix: Center the visibility and delete highlights in Designer layer rows while keeping the full row height clickable. ([#49](https://github.com/ohne-b/crosshair-rs/pull/49))
- feat: Add square arrows to the Movement headers and a divider between the keyboard and controller rows. ([#51](https://github.com/ohne-b/crosshair-rs/pull/51))
- feat: Show empty keybinds as **Unbound**, with room for the full Movement label at 200% text size. ([#51](https://github.com/ohne-b/crosshair-rs/pull/51))
- feat: Label the first Discord Rich Presence button **Free Download**. **Join Discord** opens the community invite. ([#53](https://github.com/ohne-b/crosshair-rs/pull/53))

## [v0.4.0-rc.3](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.4.0-rc.3) 2026-11-23

- feat: Add square direction arrows to the darker Movement header and a divider between the keyboard and controller rows. ([#51](https://github.com/ohne-b/crosshair-rs/pull/51))
- feat: Show empty keybinds with a muted **Unbound** label. All four Movement labels fit at 200% text size. ([#51](https://github.com/ohne-b/crosshair-rs/pull/51))

## [v0.4.0-rc.2](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.4.0-rc.2) 2026-11-22

- feat: Edit keyboard and controller Movement bindings in a shared direction grid. Click any empty cell to bind it. ([#49](https://github.com/ohne-b/crosshair-rs/pull/49))
- fix: Show a Movement binding’s clear button beside its label on hover or keyboard focus, with matching highlight heights. ([#49](https://github.com/ohne-b/crosshair-rs/pull/49))
- fix: Hide the star and trash buttons when the pointer leaves a saved crosshair after favoriting or unfavoriting it. Keyboard focus still reveals both buttons. ([#49](https://github.com/ohne-b/crosshair-rs/pull/49))
- fix: Add space between entries in the profile picker and the library sort menu. ([#49](https://github.com/ohne-b/crosshair-rs/pull/49))
- fix: Center the Designer layer visibility and delete highlights while keeping the full row height clickable. ([#49](https://github.com/ohne-b/crosshair-rs/pull/49))

## [v0.4.0-rc.1](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.4.0-rc.1) 2026-11-22

- Bind a controller button, trigger or stick direction alongside a keyboard or mouse shortcut for any action or saved crosshair. ([#47](https://github.com/ohne-b/crosshair-rs/pull/47))
- Edit both bindings side by side in Keybinds, with a separate Movement row for each device. Clearing a binding keeps the saved crosshair shortcut available to rebind. ([#47](https://github.com/ohne-b/crosshair-rs/pull/47))

## [v0.3.0](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.3.0) 2026-11-22

- fix: Drag a closed crosshair gap open again in whole pixels. ([#43](https://github.com/ohne-b/crosshair-rs/pull/43))
- fix: Click through gaps in a layer to select the shape underneath. ([#43](https://github.com/ohne-b/crosshair-rs/pull/43))
- feat: Drop a preset onto the library import panel or browse for a file. ([#43](https://github.com/ohne-b/crosshair-rs/pull/43))
- feat: Drop images onto the Designer’s Image panel. Both import icons light up when you drag a supported file over them. ([#43](https://github.com/ohne-b/crosshair-rs/pull/43))
- fix: Skip wheel scrolling animations when Windows animation effects are off. ([#42](https://github.com/ohne-b/crosshair-rs/pull/42))
- fix: Use the Windows Start entry and retire the installer’s `/STARTMENU` switch. ([#41](https://github.com/ohne-b/crosshair-rs/pull/41))
- fix: Compare stable release notes with the previous stable tag. ([#41](https://github.com/ohne-b/crosshair-rs/pull/41))
- docs: Download the Windows installer directly from the README. ([#38](https://github.com/ohne-b/crosshair-rs/pull/38))
- feat: See how Crosshair V2 and OpenCrosshair compare in the website and README RAM charts. ([#44](https://github.com/ohne-b/crosshair-rs/pull/44))
- fix: Keep website sections below the fixed header and scroll back from Credits to the RAM chart. ([#44](https://github.com/ohne-b/crosshair-rs/pull/44))

## [v0.3.0-rc.1](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.3.0-rc.1) 2026-11-22

- fix: Reopen a closed crosshair gap in whole pixels when dragging a resize handle. ([#43](https://github.com/ohne-b/crosshair-rs/pull/43))
- fix: Click through gaps in a layer to select the shape underneath. ([#43](https://github.com/ohne-b/crosshair-rs/pull/43))
- feat: Drop preset files onto the library import panel or browse for a file. ([#43](https://github.com/ohne-b/crosshair-rs/pull/43))
- feat: Drop images onto the Designer’s Image panel. Both panels highlight their icon when you drag a supported file over them. ([#43](https://github.com/ohne-b/crosshair-rs/pull/43))
- fix: Skip wheel scrolling animations when Windows animation effects are off. ([#42](https://github.com/ohne-b/crosshair-rs/pull/42))
- fix: Use the Windows Start entry and retire the installer’s legacy `/STARTMENU` switch. ([#41](https://github.com/ohne-b/crosshair-rs/pull/41))
- fix: Compare stable release notes with the previous stable tag. ([#41](https://github.com/ohne-b/crosshair-rs/pull/41))
- docs: Download the stable Windows installer directly from the README. ([#38](https://github.com/ohne-b/crosshair-rs/pull/38))

## [v0.2.0](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.2.0) 2026-11-21

- feat: Resize shapes, gaps and dots with corner handles. Rotated handles show the matching cursor, and sliders give finer control over small values. ([#32](https://github.com/ohne-b/crosshair-rs/pull/32))
- fix: Keep small crosshairs symmetric when zoomed, including touching tips, arcs and blur. The center marker stays visible against the pixel grid and alignment guides appear while dragging. ([#32](https://github.com/ohne-b/crosshair-rs/pull/32))
- refactor: Zoom the canvas around the mouse pointer with the wheel. The Fit and 100% buttons have been removed. ([#32](https://github.com/ohne-b/crosshair-rs/pull/32))
- feat: Export an editable JSON preset directly from the current draft, including unsaved changes. The File menu has labeled actions with icons, and Save highlights pending edits. ([#32](https://github.com/ohne-b/crosshair-rs/pull/32))
- feat: See available updates above Settings in the editor sidebar. ([#32](https://github.com/ohne-b/crosshair-rs/pull/32))
- fix: Show a checkmark after saving a crosshair from Browse and allow saving another copy. ([#31](https://github.com/ohne-b/crosshair-rs/pull/31))
- fix: Restore rendering in the pinned Game Bar widget. Display settings show when to open and pin the widget and keep the desktop crosshair visible until Game Bar is ready. ([#30](https://github.com/ohne-b/crosshair-rs/pull/30))
- fix: Preserve shortcut choices during upgrades and let setup retry if Windows reports the app is in use. ([#30](https://github.com/ohne-b/crosshair-rs/pull/30))
- fix: Keep Preview and release sessions separate and identify their widgets in the Game Bar picker. ([#30](https://github.com/ohne-b/crosshair-rs/pull/30))
- fix: Give the engine, editor and Game Bar widget distinct process names and crosshair icons in Task Manager. ([#30](https://github.com/ohne-b/crosshair-rs/pull/30))
- fix: Use the native Windows Start entry and show the crosshair icon on new desktop shortcuts, the taskbar and the app switcher. ([#34](https://github.com/ohne-b/crosshair-rs/pull/34))
- fix: Name the Task Manager group `crosshair-rs` and keep the individual process names visible underneath. ([#34](https://github.com/ohne-b/crosshair-rs/pull/34))
- fix: Apply the launch-at-sign-in setting on existing installations when opening the app from Start or Game Bar. ([#29](https://github.com/ohne-b/crosshair-rs/pull/29))
- fix: Read the sign-in preference when General settings opens so starting the app or switching displays no longer wakes Runtime Broker for that setting. ([#30](https://github.com/ohne-b/crosshair-rs/pull/30))
- fix: Let Windows close Runtime Broker after reading or changing the sign-in setting while the overlay keeps running. ([#34](https://github.com/ohne-b/crosshair-rs/pull/34))
- feat: Link to the community Discord from the website and README. ([#27](https://github.com/ohne-b/crosshair-rs/pull/27))
- docs: Clarify Windows availability and memory use on the homepage. ([#28](https://github.com/ohne-b/crosshair-rs/pull/28))

## [v0.2.0-rc.2](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.2.0-rc.2) 2026-11-21

- fix: Give new desktop shortcuts the crosshair icon. Setup now uses the Start menu entry that Windows creates automatically. ([#34](https://github.com/ohne-b/crosshair-rs/pull/34))
- fix: Show the crosshair icon on the Windows taskbar and in the app switcher. ([#34](https://github.com/ohne-b/crosshair-rs/pull/34))
- fix: Name the overlay’s Task Manager group `crosshair-rs` while keeping separate names for the engine and editor processes. ([#34](https://github.com/ohne-b/crosshair-rs/pull/34))
- fix: Let Windows close Runtime Broker after reading or changing the launch-at-sign-in setting, even while the overlay keeps running. ([#34](https://github.com/ohne-b/crosshair-rs/pull/34))

## [v0.2.0-rc.1](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.2.0-rc.1) 2026-11-21

- feat: Drag corner handles to resize shapes, crosshair gaps and dots. Sliders give finer control over small values, and the resize cursors follow rotated handles. ([#32](https://github.com/ohne-b/crosshair-rs/pull/32))
- fix: Keep small crosshairs symmetric and preserve touching tips, arcs and blurred edges when zoomed. The canvas center is easier to distinguish from the pixel grid, and alignment guides appear only while moving layers. ([#32](https://github.com/ohne-b/crosshair-rs/pull/32))
- refactor: Remove the canvas Fit and 100% buttons. The mouse wheel zooms around the pointer. ([#32](https://github.com/ohne-b/crosshair-rs/pull/32))
- feat: Export the current draft as an editable JSON preset, including unsaved layer and animation changes. The File menu adds icons and fits its contents, and Save highlights pending edits. ([#32](https://github.com/ohne-b/crosshair-rs/pull/32))
- feat: Show available updates above Settings in the editor sidebar. ([#32](https://github.com/ohne-b/crosshair-rs/pull/32))
- fix: Restore rendering in the pinned Game Bar widget. Display settings guide you through opening and pinning, keep Desktop active until the widget is ready, and switch back after the widget clears. ([#30](https://github.com/ohne-b/crosshair-rs/pull/30))
- fix: Preserve shortcut choices and customizations during upgrades and let setup retry when Windows reports the app is in use. ([#30](https://github.com/ohne-b/crosshair-rs/pull/30))
- fix: Keep Preview and release sessions separate when both are installed. The Game Bar widget picker identifies each installation. ([#30](https://github.com/ohne-b/crosshair-rs/pull/30))
- fix: Use the crosshair icon and distinct editor, engine and Game Bar process names in Task Manager. ([#30](https://github.com/ohne-b/crosshair-rs/pull/30))
- fix: Read the Windows launch-at-sign-in setting when General settings opens. Starting the app and switching displays no longer wake Runtime Broker for this setting. ([#30](https://github.com/ohne-b/crosshair-rs/pull/30))
- fix: Apply the launch-at-sign-in option on existing installations when the app starts from the Start menu or Game Bar. ([#29](https://github.com/ohne-b/crosshair-rs/pull/29))
- fix: Show a checkmark after saving a Browse crosshair and allow saving another copy. ([#31](https://github.com/ohne-b/crosshair-rs/pull/31))
- feat: Add the community Discord link to the website navigation and README. ([#27](https://github.com/ohne-b/crosshair-rs/pull/27))
- docs: Update the homepage introduction to describe availability and memory use. ([#28](https://github.com/ohne-b/crosshair-rs/pull/28))

## [v0.1.0](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.1.0) 2026-11-20

- First stable release for Windows 11 x64. Use a desktop crosshair overlay or the bundled Xbox Game Bar widget. Closing the editor keeps the overlay running.
  ([#2](https://github.com/ohne-b/crosshair-rs/pull/2))
- Create layered crosshairs, import images, undo edits and export PNG or SVG. Equip a built-in design from Browse or save a copy to edit. Small, whole-pixel strokes stay solid when you resize a design or change the overlay scale.
  ([#9](https://github.com/ohne-b/crosshair-rs/pull/9), [#13](https://github.com/ohne-b/crosshair-rs/pull/13), [#15](https://github.com/ohne-b/crosshair-rs/pull/15))
- Set per-profile Aim actions and animate layers independently on Aim, Fire and Movement. Pan the canvas during animation playback, configure all four movement keys in one row, and bind your map key to hide the crosshair while held.
  ([#17](https://github.com/ohne-b/crosshair-rs/pull/17), [#20](https://github.com/ohne-b/crosshair-rs/pull/20), [#24](https://github.com/ohne-b/crosshair-rs/pull/24))
- Install from one Windows setup file and choose shortcuts, launch at sign-in and whether to open the app after setup. Settings shows the Windows sign-in preference and download progress. In-app updates verify the installer and its embedded package, then reopen the app after installation. Prerelease updates are optional.
  ([#4](https://github.com/ohne-b/crosshair-rs/pull/4), [#14](https://github.com/ohne-b/crosshair-rs/pull/14), [#20](https://github.com/ohne-b/crosshair-rs/pull/20))
- Join the community from the editor sidebar or optional Discord Rich Presence. The Movement row now matches its neighbors, and button tooltips have clean rounded corners.
  ([#6](https://github.com/ohne-b/crosshair-rs/pull/6), [#23](https://github.com/ohne-b/crosshair-rs/pull/23), [#25](https://github.com/ohne-b/crosshair-rs/pull/25))

## [v0.1.0-alpha.7](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.1.0-alpha.7) 2026-11-16

- Add profile-specific Aim actions for visibility and saved-crosshair switching,
  with Fire and Reload bindings. Keep the Global toggle tied to the master switch.
- Add simple per-layer animations in Designer's top-right Animate inspector,
  local preview and overlay playback with the dashboard closed. Preserve effects
  in saved documents and backups; existing designs stay static. Set duration to
  0 ms for instant changes.
- Equip Browse crosshairs by clicking their cards without adding them to Saved.
  The bookmark button still saves an editable copy.
- Fix persistent mouse focus highlights, align Aim controls and center their square
  previews. Restore compact notification strips that fill the panel corners.
  ([#17](https://github.com/ohne-b/crosshair-rs/pull/17))

## [v0.1.0-alpha.6](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.1.0-alpha.6) 2026-11-14

- Add an optional Include prereleases switch for alpha, beta and release-candidate
  updates. Keep complete version names and the existing signed setup verification.
- Handle update checks cleanly when no stable release has been published.
- Fix the layer visibility button and color pickers missing the final drag position.
- Round the Saved/Browse buttons and warning banners, align warning controls, and
  remove the extra Discord settings description.
- Look up launch-at-sign-in tasks across the package and clarify missing-installation errors.
  ([#14](https://github.com/ohne-b/crosshair-rs/pull/14))

## [v0.1.0-alpha.5](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.1.0-alpha.5) 2026-11-14

- Keep small whole-pixel crosshair strokes solid when resizing or changing overlay
  scale. Preserve smooth fractional and rotated edges.
  ([#13](https://github.com/ohne-b/crosshair-rs/pull/13))
- Keep header crosshair previews centered across sizes and display scaling.
- Add TeloqR (CS Pro) to Browse as an editable crosshair.
- Reduce the Slint attribution badge in the README.
  ([#12](https://github.com/ohne-b/crosshair-rs/pull/12))

## [v0.1.0-alpha.4](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.1.0-alpha.4) 2026-11-13

- Move Saved and Browse beside the Crosshairs heading and remove gaps between
  their hover backgrounds.
- Give delete and unsaved-edit dialogs more space between buttons.
- Replace the custom tray styling with Windows-rendered dark menus and native
  checkmarks, submenus and keyboard navigation. Respect Windows contrast themes.
- Update Shotgun and add Small white to Browse, both with editable native layers.
  ([#11](https://github.com/ohne-b/crosshair-rs/pull/11))

## [v0.1.0-alpha.3](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.1.0-alpha.3) 2026-11-13

- Install directly through Windows with the normal administrator prompt and no
  PowerShell window. Reuse a suitable installed Microsoft runtime.
  ([#5](https://github.com/ohne-b/crosshair-rs/pull/5))
- Add optional Discord Rich Presence, enabled by default, with an app logo,
  Simple and Soldier: 76 Quote styles, and a Download button. It keeps working
  with the dashboard closed and never shares crosshair names or designs.
  ([#6](https://github.com/ohne-b/crosshair-rs/pull/6))
- Fix the tray right-click crash and add transparent taskbar icons and process
  icons. Dismiss the visibility tooltip when the pointer leaves the switch.
  ([#5](https://github.com/ohne-b/crosshair-rs/pull/5), [#7](https://github.com/ohne-b/crosshair-rs/pull/7))
- Add Saved and Browse tabs with seven built-in crosshairs that save as editable
  copies. Improve favorite stars, sorting, search and shortcut thumbnails.
  ([#8](https://github.com/ohne-b/crosshair-rs/pull/8))
- Fix odd resize dimensions rounding up, transform position jumps, drag release
  and cancellation, and Undo during a drag. Preserve freehand stroke positions
  when keyboard edits arrive before the preview finishes.
  ([#9](https://github.com/ohne-b/crosshair-rs/pull/9))
- Keep dropdowns and text fields in sync after Undo and selection changes.
  Stop an opacity drag from affecting a newly selected layer.

## [v0.1.0-alpha.2](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.1.0-alpha.2) 2026-11-13

- Install from one Windows setup EXE with the Game Bar package and Microsoft
  runtime included. Separate installer scripts, verifier tools and signatures
  are no longer release downloads.
- Keep update signatures in the update metadata and verify both the installer
  and its embedded application package. Upgrade alpha 1 with the new setup EXE.
  ([#4](https://github.com/ohne-b/crosshair-rs/pull/4))

## [v0.1.0-alpha.1](https://github.com/ohne-b/crosshair-rs/releases/tag/v0.1.0-alpha.1) 2026-11-12

- First Windows 11 x64 alpha, with a desktop crosshair overlay and bundled Xbox
  Game Bar widget. ([#2](https://github.com/ohne-b/crosshair-rs/pull/2))
- Create layered crosshairs with live previews, undo, image import and PNG/SVG
  export. Organize presets and profiles, and assign global keyboard or mouse shortcuts.
- Install with the included `Install.ps1`. The Windows package is unsigned;
  the installer verifies its separate Minisign signature before requesting administrator approval.
- Fullscreen support depends on Game Bar and the game. Alpha-to-alpha upgrades
  use the release installer; the in-app updater checks stable releases only.
