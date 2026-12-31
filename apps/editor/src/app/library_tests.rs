use super::test_support::{click, key, pointer, test_pick_map};
use super::*;
use crate::{PresetGroup, PresetRow, SettingsCategory};
use slint::Model;
use slint::platform::{Key, Platform, WindowAdapter, WindowEvent, software_renderer::*};
use std::{cell::Cell, time::Duration};

fn movement_binding_x(width: f32, column: usize) -> f32 {
    let (first, pitch) = if width == 1280.0 {
        (438.0, 226.0)
    } else {
        (336.0, 164.0)
    };
    first + column as f32 * pitch
}

// Find the clear button beside the hovered label and check both painted bounds.
fn movement_clear_x(ui: &AppWindow, binding_x: f32, y: usize, size: usize) -> Result<f32> {
    let frame = ui.window().take_snapshot()?;
    let stride = frame.width() as usize;
    let row = &frame.as_slice()[y * stride..(y + 1) * stride];
    let panel = row[84];
    let binding_x = binding_x as usize;
    let binding_end = binding_x + row[binding_x..].iter().take_while(|&&p| p != panel).count();
    let gap = row[binding_end..]
        .iter()
        .take_while(|&&p| p == panel)
        .count();
    assert_eq!(gap, 4, "gap after the movement binding");
    let clear_left = binding_end + gap;
    assert_eq!(
        row[clear_left..]
            .iter()
            .take_while(|&&p| p != panel)
            .count(),
        size
    );
    let clear_x = clear_left + size / 2;
    let top = y - size / 2;
    for x in [binding_x, clear_x] {
        let painted = |y: usize| frame.as_slice()[y * stride + x] != panel;
        assert_eq!(
            [top - 1, top, top + size - 1, top + size].map(painted),
            [false, true, true, false]
        );
    }
    Ok(clear_x as f32)
}

fn snapshot(window: &MinimalSoftwareWindow, name: &str) -> Result<()> {
    if let Some(directory) = std::env::var_os("CROSSHAIR_UI_SNAPSHOT") {
        let size = window.window().size();
        let mut pixels =
            vec![slint::Rgb8Pixel::default(); size.width as usize * size.height as usize];
        slint::platform::update_timers_and_animations();
        window.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, size.width as usize);
        });
        let raster = crosshair_renderer::Raster {
            width: size.width,
            height: size.height,
            origin: [0, 0],
            pixels: pixels.iter().flat_map(|p| [p.r, p.g, p.b, 255]).collect(),
        };
        std::fs::write(
            std::path::Path::new(&directory).join(name),
            raster.to_png()?,
        )?;
    }
    Ok(())
}

fn timed_test_window(clock: Rc<Cell<Duration>>) -> Result<(AppWindow, Rc<MinimalSoftwareWindow>)> {
    struct Headless(Rc<MinimalSoftwareWindow>, Rc<Cell<Duration>>);
    impl Platform for Headless {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
            Ok(self.0.clone())
        }
        fn duration_since_start(&self) -> Duration {
            self.1.get()
        }
    }
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless(window.clone(), clock)))?;
    let ui = AppWindow::new()?;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    Ok((ui, window))
}

#[test]
fn automatic_profiles_are_independent_of_the_filter_and_editor_selection() -> Result<()> {
    let (ui, window) = timed_test_window(Rc::new(Cell::default()))?;
    let store = ui.global::<Store>();
    let mut app = test_support::app(&ui);
    let (client, commands) = Client::recording_for_test();
    app.client = client;
    let profile = Profile::new("Precision", app.state.presets[1].id);
    let target = profile.id;
    app.state.profiles.push(profile);
    let name = "Game.exe";
    let identity = if cfg!(target_os = "linux") {
        "linux:Game.exe"
    } else {
        name
    };
    app.state.settings.app_filter.add(identity)?;
    app.action("app-profile-add", name)?;
    let Some(Command::SetSettings { settings, .. }) = commands().pop() else {
        anyhow::bail!("Expected an app assignment")
    };
    assert_eq!(
        settings.assigned_profile(identity),
        Some(app.state.active_profile)
    );
    assert_eq!(settings.app_filter, app.state.settings.app_filter);
    app.state.settings = settings;
    app.action("app-profile-add", name)?;
    assert!(commands().is_empty());
    store.set_page(3);
    store.set_connected(true);
    app.refresh();
    ui.show()?;
    click(&ui, 125.0, 170.0); // Visibility & Profiles
    assert_eq!(store.get_settings_category(), SettingsCategory::Visibility);
    assert_eq!(store.get_modal_kind(), 0);
    snapshot(&window, "visibility.png")?;
    let actions = Rc::new(RefCell::new(Vec::new()));
    let recorded = actions.clone();
    store.on_action(move |action, value| recorded.borrow_mut().push((action, value)));
    click(&ui, 850.0, 474.0); // Assigned profile
    snapshot(&window, "automatic-profiles.png")?;
    key(&ui, Key::DownArrow);
    key(&ui, Key::Return);
    let (action, value) = actions.borrow_mut().pop().expect("profile selection");
    app.action(&action, &value)?;
    let Some(Command::SetSettings { settings, .. }) = commands().pop() else {
        anyhow::bail!("Expected a reassignment")
    };
    assert_eq!(settings.assigned_profile(identity), Some(target));
    app.state.settings = settings;
    app.status.active_profile = target;
    app.status.automatic_profile = true;
    app.refresh();
    assert_eq!(store.get_profile_index(), 0);
    assert!(store.get_automatic_profile());
    let row = store.get_app_profiles().row_data(0).unwrap();
    assert_eq!(row.label, name);
    assert_eq!(row.choice_index, 1);
    snapshot(&window, "assigned-profile.png")?;
    for (x, expected) in [
        (855.0, "rename-profile"),
        (897.0, "duplicate-profile"),
        (939.0, "export-profile"),
        (981.0, "delete-profile"),
    ] {
        click(&ui, x, 196.0);
        assert_eq!(
            actions.borrow_mut().pop(),
            Some((expected.into(), app.state.active_profile.to_string().into()))
        );
    }
    click(&ui, 950.0, 138.0); // Create profile
    let (action, value) = actions.borrow_mut().pop().expect("create profile");
    app.action(&action, &value)?;
    assert_eq!(store.get_modal_kind(), 2);
    app.action("modal-cancel", "")?;
    assert_eq!(store.get_modal_kind(), 0);
    assert_eq!(store.get_settings_category(), SettingsCategory::Visibility);
    click(&ui, 900.0, 310.0); // Crosshair visibility
    key(&ui, Key::DownArrow);
    key(&ui, Key::DownArrow);
    key(&ui, Key::Return);
    assert_eq!(
        actions.borrow_mut().pop(),
        Some(("app-filter-mode".into(), "2".into()))
    );
    app.state.settings.app_filter.mode = AppFilterMode::Only;
    app.refresh();
    assert_eq!(store.get_selected_apps().row_count(), 1);
    assert_eq!(store.get_app_profiles().row_count(), 1);
    snapshot(&window, "visibility-and-profiles.png")?;
    click(&ui, 977.0, 590.0); // Remove the assignment, keeping the visibility rule
    let (action, value) = actions.borrow_mut().pop().expect("remove assignment");
    app.action(&action, &value)?;
    assert!(
        matches!(commands().as_slice(), [Command::SetSettings { settings, .. }]
        if settings.app_profiles.is_empty() && settings.app_filter.contains(identity))
    );
    store.set_linux(true);
    ui.window().set_size(slint::LogicalSize::new(960.0, 640.0));
    snapshot(&window, "visibility-linux.png")?;
    click(&ui, 480.0, 390.0); // App ID for the visibility filter
    key(&ui, "org.example.Game");
    key(&ui, Key::Return);
    assert_eq!(
        actions.borrow_mut().pop(),
        Some(("app-filter-add".into(), "org.example.Game".into()))
    );
    ui.global::<crate::Theme>().set_text_scale(2.0);
    snapshot(&window, "visibility-linux-large.png")?;
    Ok(())
}

#[test]
fn game_detection_edits_exceptions_separately_from_selected_apps() -> Result<()> {
    let (ui, window) = timed_test_window(Rc::new(Cell::default()))?;
    let store = ui.global::<Store>();
    let mut app = test_support::app(&ui);
    let (client, commands) = Client::recording_for_test();
    app.client = client;
    let settings = || match commands().pop() {
        Some(Command::SetSettings { settings, .. }) => settings,
        _ => panic!("Expected updated visibility settings"),
    };
    let actions = Rc::new(RefCell::new(Vec::new()));
    let recorded = actions.clone();
    store.on_action(move |action, value| recorded.borrow_mut().push((action, value)));
    let apply = |app: &mut App| -> Result<()> {
        let (action, value) = actions.borrow_mut().pop().expect("visibility action");
        app.action(&action, &value)?;
        app.state.settings = settings();
        app.refresh();
        Ok(())
    };
    app.action("app-filter-add", "Launcher.exe")?;
    app.state.settings = settings();
    let selected = app.state.settings.app_filter.apps.clone();
    store.set_page(3);
    store.set_connected(true);
    store.set_settings_category(SettingsCategory::Visibility);
    app.refresh();
    ui.show()?;
    click(&ui, 900.0, 310.0);
    key(&ui, Key::DownArrow);
    key(&ui, Key::Return);
    apply(&mut app)?;
    assert_eq!(app.state.settings.app_filter.mode, AppFilterMode::Games);
    assert_eq!(store.get_selected_apps().row_count(), 0);

    app.action("app-filter-add", "Launcher.exe")?;
    app.state.settings = settings();
    app.refresh();
    assert_eq!(
        store.get_selected_apps().row_data(0).unwrap().choice_index,
        0
    );
    click(&ui, 850.0, 414.0);
    key(&ui, Key::DownArrow);
    key(&ui, Key::Return);
    apply(&mut app)?;
    assert!(!app.state.settings.app_filter.exceptions[0].include);
    assert_eq!(
        store.get_selected_apps().row_data(0).unwrap().choice_index,
        1
    );
    snapshot(&window, "game-exceptions.png")?;
    click(&ui, 977.0, 414.0);
    apply(&mut app)?;
    assert!(app.state.settings.app_filter.exceptions.is_empty());
    assert_eq!(app.state.settings.app_filter.apps, selected);
    Ok(())
}

#[test]
fn app_filter_repaints_when_switching_through_everywhere() -> Result<()> {
    let (ui, window) = timed_test_window(Rc::new(Cell::default()))?;
    let store = ui.global::<Store>();
    let mut app = test_support::app(&ui);
    app.state.settings.app_filter.apps = (1..=6).map(|i| format!("Game{i}.exe")).collect();
    store.set_page(3);
    ui.show()?;
    store.set_settings_category(SettingsCategory::Visibility);

    let size = ui.window().size();
    let stride = size.width as usize;
    let mut pixels = vec![slint::Rgb8Pixel::default(); stride * size.height as usize];
    let draw = |pixels: &mut [slint::Rgb8Pixel]| {
        slint::platform::update_timers_and_animations();
        window.draw_if_needed(|renderer| {
            renderer.set_repaint_buffer_type(RepaintBufferType::ReusedBuffer);
            renderer.render(pixels, stride);
        });
    };
    for mode in [
        AppFilterMode::Only,
        AppFilterMode::Everywhere,
        AppFilterMode::Except,
    ] {
        app.state.settings.app_filter.mode = mode;
        app.refresh();
        draw(&mut pixels);
    }
    let switched = pixels.clone();
    store.set_settings_category(SettingsCategory::Display);
    draw(&mut pixels);
    store.set_settings_category(SettingsCategory::Visibility);
    draw(&mut pixels);
    if let Some(i) = switched.iter().zip(pixels).position(|(a, b)| *a != b) {
        panic!(
            "Switching filter modes left different pixels than reopening at ({}, {})",
            i % stride,
            i / stride
        );
    }
    Ok(())
}

#[test]
fn only_floating_linux_frames_have_transparent_corners_and_an_outline() -> Result<()> {
    let (ui, _window) = timed_test_window(Rc::new(Cell::default()))?;
    let store = ui.global::<Store>();
    let theme = ui.global::<crate::Theme>();
    ui.show()?;

    let check = |outlined: bool, rounded: bool| -> Result<()> {
        let frame = ui.window().take_snapshot()?;
        let pixels = frame.as_slice();
        let width = frame.width() as usize;
        for i in [0, width - 1, pixels.len() - width, pixels.len() - 1] {
            assert_eq!(pixels[i].a, if rounded { 0 } else { 255 });
        }
        let edge = if outlined {
            theme.get_border()
        } else {
            theme.get_surface()
        };
        let pixel = pixels[width / 2];
        assert_eq!(
            [pixel.r, pixel.g, pixel.b],
            [edge.red(), edge.green(), edge.blue()]
        );
        Ok(())
    };

    check(false, false)?;
    store.set_linux(true);
    check(true, false)?;
    store.set_transparent_frame(true);
    check(true, true)?;
    ui.window().set_maximized(true);
    check(false, false)?;
    ui.window().set_maximized(false);
    check(true, true)?;
    store.set_system_title_bar(true);
    check(false, false)
}

#[test]
fn linux_title_bar_keeps_one_set_of_window_controls() -> Result<()> {
    let (ui, _window) = timed_test_window(Rc::new(Cell::default()))?;
    let store = ui.global::<Store>();
    store.set_linux(true);
    store.set_connected(true);
    ui.show()?;
    slint::platform::update_timers_and_animations();
    let actions = Rc::new(RefCell::new(Vec::new()));
    let recorded = actions.clone();
    store.on_action(move |action, _| recorded.borrow_mut().push(action.to_string()));

    for x in [1165., 1211., 1257.] {
        click(&ui, x, 24.);
    }
    assert_eq!(
        *actions.borrow(),
        ["window-minimize", "window-maximize", "window-close"]
    );

    store.set_system_title_bar(true);
    actions.borrow_mut().clear();
    click(&ui, 1211., 24.);
    assert_eq!(*actions.borrow(), ["toggle-visible"]);
    Ok(())
}

#[test]
fn editor_acceleration_uses_acknowledged_settings_and_preserves_other_choices() -> Result<()> {
    let (ui, window) = timed_test_window(Rc::new(Cell::default()))?;
    let store = ui.global::<Store>();
    let mut app = test_support::app(&ui);
    store.set_page(3);
    store.set_settings_category(SettingsCategory::General);
    store.set_connected(true);
    let (client, commands) = Client::recording_for_test();
    app.client = client;
    app.state.settings.theme = AppTheme::Oled;
    app.refresh();
    assert!(!store.get_hardware_acceleration());
    assert!(app.action("hardware-acceleration", "invalid").is_err());
    assert!(commands().is_empty());
    // Resolve the General page's startup status callback before recording clicks.
    slint::platform::update_timers_and_animations();
    let app = Rc::new(RefCell::new(app));
    let state = app.clone();
    store.on_action(move |action, value| state.borrow_mut().action(&action, &value).unwrap());
    ui.show()?;
    for enabled in [true, false] {
        click(&ui, 980., 568.);
        let mut app = app.borrow_mut();
        assert_ne!(store.get_hardware_acceleration(), enabled);
        let mut expected = app.state.settings.clone();
        expected.editor_hardware_acceleration = enabled;
        assert!(
            matches!(&commands()[..], [Command::SetSettings { settings, expected_revision }]
            if settings == &expected && *expected_revision == app.state.revision)
        );
        app.state.settings = expected;
        app.refresh();
        assert_eq!(store.get_hardware_acceleration(), enabled);
        drop(app);
        snapshot(&window, if enabled { "gpu-on.png" } else { "gpu-off.png" })?;
    }
    Ok(())
}

#[test]
fn theme_picker_changes_only_the_editor_and_respects_windows_contrast() -> Result<()> {
    let (ui, window) = timed_test_window(Rc::new(Cell::default()))?;
    let store = ui.global::<Store>();
    let theme = ui.global::<crate::Theme>();
    let mut app = test_support::app(&ui);
    let (client, commands) = Client::recording_for_test();
    app.client = client;
    store.set_page(3);
    store.set_settings_category(SettingsCategory::General);
    store.set_connected(true);
    store.set_startup_read(StartupRead::Ready);
    app.refresh();
    let app = Rc::new(RefCell::new(app));
    let state = app.clone();
    store.on_action(move |action, value| state.borrow_mut().action(&action, &value).unwrap());
    ui.show()?;
    snapshot(&window, "default.png")?;
    for (x, choice, name, canvas) in [
        (432., AppTheme::OhneB, "ohneb.png", [29, 26, 24]),
        (550., AppTheme::Oled, "oled.png", [0, 0, 0]),
    ] {
        click(&ui, x, 192.);
        let Some(Command::SetSettings {
            settings,
            expected_revision,
        }) = commands().pop()
        else {
            anyhow::bail!("Expected a theme change")
        };
        let mut app = app.borrow_mut();
        let mut expected = app.state.settings.clone();
        expected.theme = choice;
        assert_eq!(settings, expected);
        assert_eq!(expected_revision, app.state.revision);
        let bg = theme.get_canvas();
        assert_eq!([bg.red(), bg.green(), bg.blue()], canvas);
        let mut saved = app.state.clone();
        saved.settings = settings;
        saved.revision += 1;
        app.event(Event::Engine(0, client::Event::State(saved)))?;
        assert!(app.pending_theme.is_none());
        snapshot(&window, name)?;
    }
    let mut app = app.borrow_mut();
    let mut appearance = crate::platform::accessibility::Appearance {
        text_scale: 2.25,
        animations: false,
        colors: Some([0xffffff, 0, 0x990000, 0xffffff]),
    };
    app.event(Event::Appearance(appearance.clone()))?;
    assert_eq!(theme.get_canvas(), slint::Color::from_rgb_u8(255, 255, 255));
    assert_eq!(theme.get_accent(), slint::Color::from_rgb_u8(0, 0, 153));
    snapshot(&window, "contrast.png")?;
    appearance.colors = None;
    app.event(Event::Appearance(appearance))?;
    assert_eq!(theme.get_canvas(), slint::Color::from_rgb_u8(0, 0, 0));
    assert_eq!(theme.get_accent(), slint::Color::from_rgb_u8(249, 115, 22));
    Ok(())
}

#[cfg(windows)]
#[test]
fn visibility_settings_edit_the_windows_app_filter() -> Result<()> {
    let (ui, window) = timed_test_window(Rc::new(Cell::default()))?;
    let store = ui.global::<Store>();
    let mut app = test_support::app(&ui);
    let (client, commands) = Client::recording_for_test();
    app.client = client;
    app.status.enabled = true;
    app.status.visible = true;
    store.set_page(3);
    store.set_connected(true);
    app.refresh();
    ui.show()?;
    click(&ui, 125.0, 170.0);
    assert_eq!(store.get_settings_category(), SettingsCategory::Visibility);
    snapshot(&window, "visibility-everywhere.png")?;

    app.state.settings.app_filter.apps.push("Hades.exe".into());
    app.action("app-filter-mode", "2")?;
    let Some(Command::SetSettings {
        settings,
        expected_revision,
    }) = commands().pop()
    else {
        anyhow::bail!("Changing the filter must use the settings transaction")
    };
    assert_eq!(expected_revision, app.state.revision);
    assert_eq!(settings.app_filter.mode, AppFilterMode::Only);
    assert_eq!(settings.app_filter.apps, ["Hades.exe"]);
    app.state.settings = settings;
    app.action("app-filter-add", "HADES.EXE")?;
    assert!(commands().is_empty());
    app.action("app-filter-add", "portal2.exe")?;
    let Some(Command::SetSettings { settings, .. }) = commands().pop() else {
        anyhow::bail!("Adding a game must save its filename")
    };
    app.state.settings = settings;
    app.state.profiles[0].actions.aim_action = AimAction::ShowWhileHeld;
    app.status.visible = false;
    app.status.app_filter_hidden = true;
    app.refresh();
    assert_eq!(store.get_visibility_reason(), "Hidden by app filter");
    snapshot(&window, "visibility-selected-apps.png")?;

    let windows = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap());
    let paths = [
        "explorer.exe",
        "System32/magnify.exe",
        "System32/mmc.exe",
        "System32/notepad.exe",
        "System32/WindowsPowerShell/v1.0/powershell.exe",
        "System32/taskmgr.exe",
        "System32/winver.exe",
    ]
    .map(|relative| windows.join(relative));
    let mut options = vec![crate::AppPickerRow {
        name: "Browse for executable…".into(),
        ..Default::default()
    }];
    options.extend(paths.iter().map(|path| crate::AppPickerRow {
        name: path.file_name().unwrap().to_str().unwrap().into(),
        ..Default::default()
    }));
    let opens = Rc::new(Cell::new(0));
    let observed = opens.clone();
    let picker_model = Rc::new(RefCell::new(Weak::new()));
    let last_opened = picker_model.clone();
    store.on_app_picker_options(move |icon_size, profiles| {
        assert!(!profiles);
        observed.set(observed.get() + 1);
        let mut options = options.clone();
        crate::platform::app_picker::with_icon_factory(|factory| {
            for (row, path) in options[1..].iter_mut().zip(&paths) {
                if let Some(pixels) =
                    crate::platform::app_picker::executable_icon(factory, path, icon_size)
                {
                    row.icon = slint::Image::from_rgba8_premultiplied(pixels);
                }
            }
        });
        let rows = Rc::new(slint::VecModel::from(options));
        *last_opened.borrow_mut() = Rc::downgrade(&rows);
        rows.into()
    });
    slint::platform::update_timers_and_animations();
    assert_eq!(store.get_modal_kind(), 0);
    assert_eq!(opens.get(), 0);

    let actions = Rc::new(RefCell::new(Vec::new()));
    let recorded = actions.clone();
    store.on_action(move |action, value| recorded.borrow_mut().push((action, value)));
    click(&ui, 950.0, 364.0); // Add app.
    slint::platform::update_timers_and_animations();
    assert_eq!(opens.get(), 1);
    let explorer_icon_size = || {
        let rows = picker_model.borrow().upgrade().unwrap();
        rows.row_data(1).unwrap().icon.size().to_array()
    };
    assert_eq!(explorer_icon_size(), [18, 18]);
    snapshot(&window, "app-filter-picker.png")?;
    key(&ui, Key::Escape);
    slint::platform::update_timers_and_animations();
    assert_eq!(store.get_modal_kind(), 0);
    assert_eq!(
        picker_model.borrow().strong_count(),
        0,
        "dismissal releases the icon model"
    );
    assert!(actions.borrow().is_empty());
    ui.window()
        .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.25 });
    key(&ui, Key::Return); // Reopen the picker from its button.
    assert_eq!(opens.get(), 2);
    assert_eq!(explorer_icon_size(), [23, 23]);
    key(&ui, Key::DownArrow);
    key(&ui, Key::Return);
    ui.window()
        .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.0 });
    assert_eq!(
        actions.borrow_mut().pop(),
        Some(("app-filter-add".into(), "explorer.exe".into()))
    );
    click(&ui, 950.0, 364.0);
    click(&ui, 850.0, 468.0); // Third visible row in the menu.
    assert_eq!(
        actions.borrow_mut().pop(),
        Some(("app-filter-add".into(), "magnify.exe".into()))
    );
    click(&ui, 900.0, 310.0); // Show everywhere.
    key(&ui, Key::Home);
    key(&ui, Key::Return);
    assert_eq!(
        actions.borrow_mut().pop(),
        Some(("app-filter-mode".into(), "0".into()))
    );
    app.state.settings.app_filter.mode = AppFilterMode::Everywhere;
    app.refresh();
    slint::platform::update_timers_and_animations();
    assert_eq!(store.get_selected_apps().row_count(), 0);
    assert_eq!(opens.get(), 3);
    key(&ui, Key::Return);
    key(&ui, Key::End);
    key(&ui, Key::Return); // Hide in selected apps.
    assert_eq!(
        actions.borrow_mut().pop(),
        Some(("app-filter-mode".into(), "3".into()))
    );
    app.state.settings.app_filter.mode = AppFilterMode::Except;
    app.refresh();
    slint::platform::update_timers_and_animations();
    assert_eq!(store.get_selected_apps().row_count(), 2);
    assert!(actions.borrow().is_empty());
    app.action("app-filter-remove", "Hades.exe")?;
    assert!(
        matches!(&commands()[..], [Command::SetSettings { settings, .. }] if settings.app_filter.apps == ["portal2.exe"])
    );
    if std::env::var_os("CROSSHAIR_UI_SNAPSHOT").is_some() {
        app.state.settings.app_filter.mode = AppFilterMode::Only;
        app.state.settings.app_filter.apps = [
            "Celeste.exe",
            "DeadCells.exe",
            "Hades.exe",
            "HollowKnight.exe",
            "portal2.exe",
            "Risk of Rain 2.exe",
            "SlayTheSpire.exe",
            "Terraria.exe",
        ]
        .map(String::from)
        .to_vec();
        app.refresh();
        store.set_keyboard_navigation(false);
        pointer(&ui, 1, 32.0, 48.0);
        snapshot(&window, "app-filter-eight-apps.png")?;
        click(&ui, 950.0, 364.0);
        assert_eq!(opens.get(), 4);
        snapshot(&window, "app-filter-eight-apps-picker.png")?;
    }
    Ok(())
}

#[test]
fn settings_tooltip_has_a_uniform_fill_inside_its_corners() -> Result<()> {
    let clock = Rc::new(Cell::default());
    let (ui, window) = timed_test_window(clock.clone())?;
    ui.global::<Store>().set_connected(true);
    ui.show()?;
    pointer(&ui, 1, 28.0, 637.0);
    let before = ui.window().take_snapshot()?;
    clock.set(Duration::from_secs(1));
    slint::platform::update_timers_and_animations();
    let after = ui.window().take_snapshot()?;
    snapshot(&window, "settings-tooltip.png")?;

    let stride = after.width() as usize;
    let changed =
        |x: usize, y: usize| before.as_slice()[y * stride + x] != after.as_slice()[y * stride + x];
    let top = (637..706)
        .find(|&y| changed(45, y))
        .context("Settings tooltip did not appear")?;
    let bottom = (top..706).rfind(|&y| changed(45, y)).unwrap();
    let left = (0..45).find(|&x| changed(x, top + 10)).unwrap();
    let right = (45..180).rfind(|&x| changed(x, top + 10)).unwrap();
    for y in [top + 2, bottom - 2] {
        let pixel = |x: usize| after.as_slice()[y * stride + x];
        assert_eq!(pixel(left + 4), pixel(left + 12));
        assert_eq!(pixel(right - 4), pixel(right - 12));
    }
    let theme = ui.global::<crate::Theme>();
    theme.set_high_contrast(true);
    theme.set_system_background(slint::Color::from_rgb_u8(255, 255, 255));
    theme.set_system_text(slint::Color::from_rgb_u8(0, 0, 0));
    let contrast = ui.window().take_snapshot()?;
    assert_eq!(
        contrast.as_slice()[(top + 5) * stride + left + 8],
        slint::Rgba8Pixel::new(255, 255, 255, 255)
    );
    assert!(
        (top + 5..bottom - 4)
            .any(|y| (left + 6..right - 5).any(|x| contrast.as_slice()[y * stride + x].r < 64))
    );
    ui.hide()?;
    Ok(())
}

#[test]
fn sidebar_update_link_opens_updates_and_shows_the_offered_version() -> Result<()> {
    let clock = Rc::new(Cell::default());
    let (ui, _) = timed_test_window(clock.clone())?;
    let store = ui.global::<Store>();
    let app = RefCell::new(test_support::app(&ui));
    store.on_action(move |action, value| app.borrow_mut().action(&action, &value).unwrap());
    ui.show()?;
    for (phase, version, connected, visible) in [
        (0, "", true, false),
        (1, "0.2.0", true, false),
        (2, "", true, false),
        (3, "0.2.0", true, true),
        (4, "0.2.0", true, true),
        (5, "0.2.0", true, true),
        (6, "0.2.0", true, false),
        (7, "", true, false),
        (7, "0.2.0", true, true),
        (3, "0.2.0", false, false),
    ] {
        store.set_page(0);
        store.set_settings_category(SettingsCategory::General);
        store.set_connected(connected);
        store.set_update_phase(phase);
        store.set_update_version(version.into());
        click(&ui, 28.0, 593.0); // The footer row immediately above Settings.
        assert_eq!(
            (store.get_page(), store.get_settings_category()),
            if visible {
                (3, SettingsCategory::Updates)
            } else {
                (0, SettingsCategory::General)
            }
        );
    }
    store.set_connected(true);
    store.set_update_phase(3);
    let tooltip_right_edge = |version: &str| -> Result<usize> {
        let hover = |x, y| pointer(&ui, 1, x, y);
        hover(400.0, 600.0);
        store.set_update_version(version.into());
        hover(28.0, 593.0);
        let before = ui.window().take_snapshot()?;
        clock.set(clock.get() + Duration::from_secs(1));
        slint::platform::update_timers_and_animations();
        let after = ui.window().take_snapshot()?;
        let stride = after.width() as usize;
        (50..350)
            .rfind(|&x| {
                (594..661).any(|y| {
                    let at = y * stride + x;
                    before.as_slice()[at] != after.as_slice()[at]
                })
            })
            .context("No update tooltip above Settings")
    };
    let stable = tooltip_right_edge("0.2.0")?;
    assert!(tooltip_right_edge("0.2.0-rc.12")? > stable);
    ui.hide()?;
    Ok(())
}

#[test]
fn layer_actions_center_their_highlight_and_keep_full_height_hit_targets() -> Result<()> {
    let (ui, window) = pixel_test_window()?;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    let store = ui.global::<Store>();
    store.set_connected(true);
    store.set_page(1);
    store.set_document_open(true);
    store.set_wide(true);
    store.set_layers(
        Rc::new(slint::VecModel::from(vec![crate::LayerRow {
            id: "test".into(),
            name: "Crosshair".into(),
            kind: "Crosshair".into(),
            shown: true,
            selected: true,
            ..Default::default()
        }]))
        .into(),
    );
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    store.on_action(move |a, v| recorded.borrow_mut().push((a.to_string(), v.to_string())));
    ui.show()?;
    snapshot(&window, "layer-eye.png")?;
    for (x, hit_y, action) in [(221, 158, "layer-visible"), (255, 193, "delete-layer")] {
        pointer(&ui, 1, x as f32, hit_y as f32);
        let frame = ui.window().take_snapshot()?;
        let pixel = |y| frame.as_slice()[y * frame.width() as usize + x];
        // The 38 px selected row has 3 px of padding above and below the highlight.
        assert_eq!(pixel(159), pixel(192), "{action} vertical padding");
        assert_eq!(
            pixel(159),
            frame.as_slice()[159 * frame.width() as usize + 175]
        );
        assert_ne!(pixel(160), pixel(159), "{action} highlight top");
        assert_eq!(pixel(191), pixel(160), "{action} highlight bottom");
        if action == "delete-layer" {
            snapshot(&window, "layer-action-hover.png")?;
        }
        events.borrow_mut().clear();
        click(&ui, x as f32, hit_y as f32);
        assert_eq!(*events.borrow(), [(action.into(), "test".into())]);
    }
    ui.hide()?;
    Ok(())
}

fn pixel_test_window() -> Result<(AppWindow, Rc<MinimalSoftwareWindow>)> {
    struct Headless(Rc<MinimalSoftwareWindow>);
    impl Platform for Headless {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
            Ok(self.0.clone())
        }
    }
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless(window.clone())))?;
    let ui = AppWindow::new()?;
    Ok((ui, window))
}

#[test]
fn file_menu_fits_its_five_icon_rows_at_both_text_sizes() -> Result<()> {
    let (ui, _window) = pixel_test_window()?;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    let store = ui.global::<Store>();
    store.set_page(1);
    store.set_document_open(true);
    store.set_document_id("draft".into());
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    store.on_action(move |action, argument| recorded.borrow_mut().push((action, argument)));
    ui.show()?;
    for (scale, row_height) in [(1.0, 32), (2.0, 40)] {
        ui.global::<crate::Theme>().set_text_scale(scale);
        let before = ui.window().take_snapshot()?;
        click(&ui, 315.0, 70.0);
        let menu = ui.window().take_snapshot()?;
        let left = store.get_menu_x().round() as usize;
        let top = store.get_menu_y().round() as usize;
        let stride = menu.width() as usize;
        if scale == 2.0 {
            let extended_row = (top + 10) * stride + left + 220;
            assert_ne!(
                menu.as_slice()[extended_row],
                before.as_slice()[extended_row]
            );
        }
        for i in 0..5 {
            let center = top + 8 + i * (row_height + 2) + row_height / 2;
            assert!(
                (center - 9..center + 9)
                    .flat_map(|y| &menu.as_slice()[y * stride + left + 18..y * stride + left + 36])
                    .filter(|pixel| pixel.r > 90)
                    .count()
                    >= 12,
                "Missing icon in row {i}"
            );
        }
        let bottom = top + 16 + 5 * row_height + 4 * 2;
        let outside = bottom * stride + left + 160;
        assert_ne!(
            menu.as_slice()[outside - 2 * stride],
            before.as_slice()[outside - 2 * stride]
        );
        assert_eq!(menu.as_slice()[outside], before.as_slice()[outside]);
        click(
            &ui,
            (left + 55) as f32,
            (bottom - 8 - row_height / 2) as f32,
        );
        assert_eq!(
            events.borrow_mut().pop(),
            Some(("export-draft".into(), "draft".into()))
        );
    }
    ui.hide()?;
    Ok(())
}

#[test]
fn designer_file_import_accepts_presets_and_pasted_codes() -> Result<()> {
    let (ui, _window) = pixel_test_window()?;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    let store = ui.global::<Store>();
    store.set_page(1);
    store.set_connected(true);
    store.set_document_open(true);
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    store.on_action(move |name, value| recorded.borrow_mut().push((name, value)));
    let pointer = Rc::new(Cell::new((0.0, 0.0)));
    let pos = pointer.clone();
    ui.on_file_pointer(move || pos.get());
    ui.show()?;
    ui.window().take_snapshot()?;

    let open = || {
        slint::platform::update_timers_and_animations();
        click(&ui, 315.0, 70.0);
        let anchor = (store.get_menu_x(), store.get_menu_y());
        click(&ui, anchor.0 + 55.0, anchor.1 + 92.0);
        assert_eq!((store.get_menu_x(), store.get_menu_y()), anchor);
        assert!(!ui.get_image_drop_target());
    };
    open();
    key(&ui, Key::Return);
    open();
    key(&ui, Key::Tab);
    key(&ui, Key::Return);
    open();
    pointer.set((store.get_menu_x() + 25.0, store.get_menu_y() + 25.0));
    ui.invoke_file_dropped("layer.png".into(), false);
    ui.invoke_file_dropped("crosshair.json".into(), true);
    assert_eq!(
        *events.borrow(),
        [
            ("import".into(), "".into()),
            ("paste-game-code".into(), "".into()),
            ("import".into(), "crosshair.json".into())
        ]
    );
    assert!(ui.get_image_drop_target());
    ui.hide()?;
    Ok(())
}

#[test]
fn preview_menu_precedes_use_and_remains_available_when_equipped() -> Result<()> {
    let (ui, window) = pixel_test_window()?;
    let store = ui.global::<Store>();
    store.set_page(1);
    store.set_document_open(true);
    store.set_document_active(false);
    store.set_document_name("Classic green".into());
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    store.on_action(move |action, argument| recorded.borrow_mut().push((action, argument)));
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    ui.show()?;
    snapshot(&window, "preview-toolbar.png")?;
    click(&ui, 880., 70.);
    snapshot(&window, "preview-picker.png")?;
    click(&ui, 860., 119.);
    assert_eq!(
        events.borrow_mut().pop(),
        Some(("background".into(), "Mirage".into()))
    );
    click(&ui, 946., 70.);
    assert_eq!(
        events.borrow_mut().pop(),
        Some(("use-document".into(), "".into()))
    );
    store.set_document_active(true);
    click(&ui, 936., 70.);
    click(&ui, 916., 119.);
    assert_eq!(
        events.borrow_mut().pop(),
        Some(("background".into(), "Mirage".into()))
    );
    store.set_document_active(false);
    ui.window().set_size(slint::LogicalSize::new(960.0, 640.0));
    ui.global::<crate::Theme>().set_text_scale(2.);
    store.set_scene_name("Screenshot".into());
    store.set_scene_image(preview::image(&crate::features::scenes::load(
        "Mirage", None,
    )?));
    snapshot(&window, "preview-compact.png")?;
    ui.hide()?;
    Ok(())
}

#[test]
fn share_menu_dispatches_each_draft_export_at_both_text_sizes() -> Result<()> {
    let (ui, _window) = pixel_test_window()?;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    let store = ui.global::<Store>();
    store.set_page(1);
    store.set_document_open(true);
    store.set_document_id("draft".into());
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    store.on_action(move |action, argument| recorded.borrow_mut().push((action, argument)));
    ui.show()?;
    for (scale, height) in [(1.0, 32.0), (2.0, 40.0)] {
        ui.global::<crate::Theme>().set_text_scale(scale);
        for (row, expected) in [
            ("export-png", ""),
            ("export-svg", ""),
            ("export-draft", "draft"),
            ("copy-native-code", ""),
            ("copy-cs2-code", ""),
            ("copy-valorant-code", ""),
        ]
        .into_iter()
        .enumerate()
        {
            click(&ui, 1080.0, 70.0);
            let y = store.get_menu_y() + 8.0 + row as f32 * (height + 2.0) + height / 2.0;
            click(&ui, 1080.0, y);
            assert_eq!(
                events.borrow_mut().pop(),
                Some((expected.0.into(), expected.1.into())),
                "Share row {row} at scale {scale}"
            );
        }
    }
    ui.hide()?;
    Ok(())
}

fn mark_canvas_origin(store: &Store<'_>) {
    let dot = crosshair_renderer::Raster {
        width: 1,
        height: 1,
        origin: [0, 0],
        pixels: vec![255, 0, 255, 255],
    };
    store.set_canvas_tiles(
        Rc::new(slint::VecModel::from(vec![crate::CanvasTile {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
            bitmap: preview::image(&dot),
        }]))
        .into(),
    );
}

#[test]
fn canvas_center_axes_stand_out_from_the_grid_at_one_physical_pixel() -> Result<()> {
    let (ui, _) = pixel_test_window()?;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    let store = ui.global::<Store>();
    store.set_page(1);
    store.set_document_open(true);
    store.set_zoom(8.0);
    mark_canvas_origin(&store);
    ui.show()?;
    for high_contrast in [false, true] {
        if high_contrast {
            let theme = ui.global::<crate::Theme>();
            theme.set_high_contrast(true);
            theme.set_system_background(slint::Color::from_rgb_u8(255, 255, 255));
            theme.set_system_text(slint::Color::from_rgb_u8(0, 0, 0));
        }
        let frame = ui.window().take_snapshot()?;
        let pixels = frame.as_slice();
        let stride = frame.width() as usize;
        let origin = pixels
            .iter()
            .position(|p| (p.r, p.g, p.b) == (255, 0, 255))
            .unwrap();
        // Sample outside the marker, between two perpendicular grid lines.
        for (axis, across) in [(origin + 19, stride), (origin + 19 * stride, 1)] {
            for neighbor in [axis - across, axis + across, axis + 8 * across] {
                assert!(pixels[axis].r.abs_diff(pixels[neighbor].r) >= 32);
            }
            if high_contrast {
                assert_eq!(pixels[axis].r, 0);
            }
        }
    }
    ui.hide()?;
    Ok(())
}

#[test]
fn canvas_alignment_dots_only_appear_during_layer_moves() -> Result<()> {
    let (ui, _) = pixel_test_window()?;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    let store = ui.global::<Store>();
    store.set_page(1);
    store.set_zoom(8.0);
    let mut app = test_support::app(&ui);
    let mut preset = app.state.presets[0].clone();
    let layer = &mut preset.layers[0];
    layer.content = Content::Rectangle(Rectangle {
        width: 16.0,
        height: 16.0,
        ..Default::default()
    });
    let mut renderer = crosshair_renderer::Renderer::new()?;
    app.bounds = vec![(layer.id, renderer.canvas_layer_bounds(layer)?)];
    app.anchors.insert(layer.id, renderer.anchor_point(layer)?);
    app.hits = test_pick_map(&preset)?;
    app.document.open(preset)?;
    app.refresh_document();
    let app = RefCell::new(app);
    store.on_canvas_event(move |kind, x, y, button, shift| {
        app.borrow_mut()
            .canvas_event(kind, Point { x, y }, button, shift)
            .unwrap();
    });
    mark_canvas_origin(&store);
    ui.show()?;
    let frame = ui.window().take_snapshot()?;
    let stride = frame.width() as usize;
    let origin = frame
        .as_slice()
        .iter()
        .position(|p| (p.r, p.g, p.b) == (255, 0, 255))
        .unwrap();
    let canvas_pointer = |kind, dx, dy| {
        pointer(
            &ui,
            kind,
            (origin % stride) as f32 + dx,
            (origin / stride) as f32 + dy,
        )
    };
    let has_dots = || -> Result<bool> {
        let frame = ui.window().take_snapshot()?;
        Ok((125..137).any(|i| {
            let p = frame.as_slice()[origin + i];
            (p.r, p.g, p.b) == (234, 179, 8)
        }))
    };
    for (dx, dy, moving) in [(64.0, 64.0, false), (0.0, -85.0, false), (0.0, 0.0, true)] {
        canvas_pointer(1, dx, dy);
        canvas_pointer(0, dx, dy);
        assert!(!has_dots()?);
        canvas_pointer(1, dx + 16.0, dy);
        assert_eq!(has_dots()?, moving);
        canvas_pointer(2, dx + 16.0, dy);
        assert!(!has_dots()?);
    }
    ui.hide()?;
    Ok(())
}

#[test]
fn canvas_highlights_the_hovered_corner_and_keeps_it_during_resize() -> Result<()> {
    use slint::private_unstable_api::re_exports::{
        BuiltInMouseCursor::{EwResize, NeswResize, NsResize, NwseResize},
        MouseCursorInner::BuiltIn,
    };
    let (ui, window) = pixel_test_window()?;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    let store = ui.global::<Store>();
    store.set_page(1);
    store.set_document_open(true);
    store.on_format_number(|n| crate::features::designer::format_number(n).into());
    store.set_selection_bounds(crate::SelectionBounds {
        active: true,
        x: -12.0,
        y: -8.0,
        width: 24.0,
        height: 16.0,
        rotation: 0.0,
    });
    store.set_zoom(8.0);
    mark_canvas_origin(&store);
    ui.show()?;
    let image = ui.window().take_snapshot()?;
    let stride = image.width() as usize;
    let origin = image
        .as_slice()
        .iter()
        .position(|p| (p.r, p.g, p.b) == (255, 0, 255))
        .unwrap();
    let center = [(origin % stride) as i32, (origin / stride) as i32];
    let corners = [(-96, -64), (96, -64), (-96, 64), (96, 64)];
    let move_to = |dx, dy| {
        let position =
            slint::LogicalPosition::new((center[0] + dx) as f32, (center[1] + dy) as f32);
        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        position
    };
    let check = |active| -> Result<()> {
        let frame = ui.window().take_snapshot()?;
        for (i, (dx, dy)) in corners.iter().enumerate() {
            let pixel =
                frame.as_slice()[(center[1] + dy) as usize * stride + (center[0] + dx) as usize];
            assert_eq!(
                (pixel.r, pixel.g, pixel.b) == (249, 115, 22),
                active == Some(i)
            );
        }
        Ok(())
    };
    for (i, &(dx, dy)) in corners.iter().enumerate() {
        move_to(dx, dy);
        check(Some(i))?;
        for (angle, same_sign, opposite_sign) in [
            (0.0_f32, NwseResize, NeswResize),
            (22.0, NwseResize, NeswResize),
            (23.0, NsResize, EwResize),
            (45.0, NsResize, EwResize),
            (68.0, NeswResize, NwseResize),
            (90.0, NeswResize, NwseResize),
            (-45.0, EwResize, NsResize),
            (225.0, NsResize, EwResize),
        ] {
            let (sin, cos) = angle.to_radians().sin_cos();
            let (x, y) = (dx as f32, dy as f32);
            let hit = store.invoke_canvas_handle_at(
                192.0,
                128.0,
                angle,
                x * cos - y * sin,
                x * sin + y * cos,
            );
            assert_eq!((hit.sx, hit.sy), (x.signum(), y.signum()));
            let expected = if dx.signum() == dy.signum() {
                same_sign
            } else {
                opposite_sign
            };
            assert_eq!(
                hit.cursor,
                BuiltIn(expected),
                "corner {i} at {angle} degrees"
            );
        }
    }
    let position = move_to(96, 64);
    let button = slint::platform::PointerEventButton::Left;
    ui.window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    let position = move_to(-96, -64);
    check(Some(3))?;
    ui.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
    check(Some(0))?;
    move_to(0, 0);
    check(None)?;
    move_to(96, 64);
    snapshot(&window, "canvas-handles.png")?;
    store.set_selection_bounds(crate::SelectionBounds {
        x: -0.5,
        y: -0.5,
        width: 1.0,
        height: 1.0,
        ..store.get_selection_bounds()
    });
    store.set_zoom(1.0);
    move_to(-1, -1);
    let tiny = ui.window().take_snapshot()?;
    let grip = tiny.as_slice()[origin - stride - 1];
    // A grip centered between physical pixels blends its accent with the dark edge.
    assert!(grip.r.saturating_sub(grip.g) > 50 && grip.g.saturating_sub(grip.b) > 25);
    ui.hide()?;
    Ok(())
}

#[test]
fn preview_background_discards_late_screenshots_on_document_switch() -> Result<()> {
    let (ui, _) = pixel_test_window()?;
    let mut app = test_support::app(&ui);
    let store = ui.global::<Store>();
    store.set_page(1);
    let draft = Preset::new("New document");
    store.set_document_id(draft.id.to_string().into());
    app.document.draft = Some(draft);
    store.set_scene_loading(true);
    app.event(Event::Background(
        Id::new_v4(),
        "Screenshot".into(),
        Err(anyhow::anyhow!("stale")),
    ))?;
    assert!(!store.get_scene_loading());
    assert!(store.get_scene_name().is_empty());
    slint::platform::update_timers_and_animations();
    store.set_scene_name("White".into());
    store.set_document_id(Id::new_v4().to_string().into());
    slint::platform::update_timers_and_animations();
    assert!(store.get_scene_name().is_empty());
    Ok(())
}

#[test]
fn preview_background_centers_at_native_size_and_preserves_edit_view() -> Result<()> {
    let (ui, window) = pixel_test_window()?;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    let store = ui.global::<Store>();
    store.set_page(1);
    store.set_document_open(true);
    store.set_zoom(8.0);
    store.set_pan_x(41.0);
    mark_canvas_origin(&store);
    ui.show()?;
    slint::platform::update_timers_and_animations();
    let before = store.get_canvas_view();
    store.set_scene_name("White".into());
    slint::platform::update_timers_and_animations();
    let frame = ui.window().take_snapshot()?;
    let pixels = frame.as_slice();
    let index = pixels
        .iter()
        .position(|p| p.r == 255 && p.g == 0 && p.b == 255)
        .unwrap();
    assert_eq!(
        pixels[index + 1],
        slint::Rgba8Pixel::new(255, 255, 255, 255)
    );
    let view = store.get_canvas_view();
    assert_eq!(view.scale, 1.0);
    assert!((view.left + view.right).abs() <= 2.0);
    for name in ["Mirage", "Inferno", "Ancient", "Anubis"] {
        store.set_scene_name(name.into());
        store.set_scene_image(preview::image(&crate::features::scenes::load(name, None)?));
        slint::platform::update_timers_and_animations();
        snapshot(&window, &format!("{}.png", name.to_lowercase()))?;
        assert_eq!(
            ui.window().take_snapshot()?.as_slice()[index],
            pixels[index]
        );
    }
    let scene = ui.window().take_snapshot()?;
    ui.window().dispatch_event(WindowEvent::PointerScrolled {
        position: slint::LogicalPosition::new(500., 400.),
        delta_x: 0.,
        delta_y: 120.,
    });
    let zoomed = ui.window().take_snapshot()?;
    assert_ne!(
        &scene.as_slice()[index + 20..index + 23],
        &zoomed.as_slice()[index + 20..index + 23]
    );
    for (kind, x) in [(0, 500.), (1, 550.), (2, 550.)] {
        pointer(&ui, kind, x, 400.);
    }
    let dragged = ui.window().take_snapshot()?;
    assert_ne!(
        &dragged.as_slice()[index + 20..index + 23],
        &zoomed.as_slice()[index + 20..index + 23]
    );
    assert_eq!(dragged.as_slice()[index], pixels[index]);
    store.set_scene_name("".into());
    slint::platform::update_timers_and_animations();
    assert_eq!(store.get_canvas_view().scale, before.scale);
    assert_eq!(store.get_canvas_view().left, before.left);
    ui.hide()?;
    Ok(())
}

#[test]
fn canvas_zoom_counts_physical_pixels_across_windows_display_scales() -> Result<()> {
    let (ui, window) = pixel_test_window()?;
    let store = ui.global::<Store>();
    store.set_page(1);
    store.set_document_open(true);
    mark_canvas_origin(&store);
    ui.show()?;
    for dpi in [1.0, 1.25, 1.5, 1.75, 2.0] {
        ui.window()
            .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: dpi });
        ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
        for zoom in [1.0, 8.0] {
            store.set_zoom(zoom);
            let mut first = None;
            for pan in [0.0, 7.0] {
                store.set_pan_x(pan);
                slint::platform::update_timers_and_animations();
                let physical = ui.window().size();
                let stride = physical.width as usize;
                let mut pixels =
                    vec![slint::Rgb8Pixel::default(); stride * physical.height as usize];
                window.draw_if_needed(|renderer| {
                    renderer.render(&mut pixels, stride);
                });
                let mut painted = pixels
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.r == 255 && p.g == 0 && p.b == 255)
                    .map(|(i, _)| i);
                let start = painted.next().expect("the canvas dot is visible");
                assert_eq!(
                    1 + painted.count(),
                    (zoom * zoom) as usize,
                    "{dpi}x display, {zoom}x zoom"
                );
                if let Some(first) = first {
                    assert_eq!(start, first + 7, "pan offsets use physical pixels");
                }
                first = Some(start);
                assert_eq!(store.get_canvas_view().scale, zoom);
            }
        }
    }
    ui.hide()?;
    Ok(())
}

#[test]
fn header_crosshair_stays_centered_when_source_size_changes() -> Result<()> {
    let (ui, window) = pixel_test_window()?;
    ui.global::<Store>()
        .on_scale_thumbnail(preview::scale_thumbnail);
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    ui.show()?;
    for dpi in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
        ui.window()
            .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: dpi });
        ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
        for size in [20u32, 21, 24, 25, 28, 31, 32, 48, 60, 80, 120, 256] {
            let mut source = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(size, size);
            let thickness = ((size / 4) & !1) + size % 2;
            let start = (size - thickness) / 2;
            for y in 0..size {
                for x in 0..size {
                    if (start..start + thickness).contains(&x)
                        || (start..start + thickness).contains(&y)
                    {
                        source.make_mut_slice()[(y * size + x) as usize] =
                            slint::Rgba8Pixel::new(255, 0, 0, 255);
                    }
                }
            }
            let raster = crosshair_renderer::Raster {
                width: size,
                height: size,
                origin: [0, 0],
                pixels: source.as_bytes().to_vec(),
            };
            ui.global::<Store>()
                .set_active_thumbnail(preview::image(&raster.thumbnail(24, 1.0)?));
            slint::platform::update_timers_and_animations();
            let physical = ui.window().size();
            let stride = physical.width as usize;
            let mut pixels = vec![slint::Rgb8Pixel::default(); stride * physical.height as usize];
            window.draw_if_needed(|renderer| {
                renderer.render(&mut pixels, stride);
            });
            let red = |x: usize, y: usize| {
                let p = pixels[y * stride + x];
                p.r > 160 && p.g < 60
            };
            let xs = (1004.0 * dpi) as usize..(1036.0 * dpi) as usize;
            let ys = (8.0 * dpi) as usize..(40.0 * dpi) as usize;
            let top = ys.clone().find(|&y| xs.clone().any(|x| red(x, y))).unwrap();
            let left = xs.clone().find(|&x| ys.clone().any(|y| red(x, y))).unwrap();
            let stem: Vec<_> = xs.filter(|&x| red(x, top)).collect();
            let center = (stem[0] + stem[stem.len() - 1] + 1) as f32 / 2.0;
            assert!(
                (center - 1020.0 * dpi).abs() <= 0.5,
                "{size}px source at {dpi} DPI: x center {center}"
            );
            let stem: Vec<_> = ys.filter(|&y| red(left, y)).collect();
            let center = (stem[0] + stem[stem.len() - 1] + 1) as f32 / 2.0;
            assert!(
                (center - 24.0 * dpi).abs() <= 0.5,
                "{size}px source at {dpi} DPI: y center {center}"
            );
        }
    }
    ui.hide()?;
    Ok(())
}

fn assert_import_icon_hover(
    idle: &slint::SharedPixelBuffer<slint::Rgba8Pixel>,
    hover: &slint::SharedPixelBuffer<slint::Rgba8Pixel>,
    left: usize,
    top: usize,
) {
    let mut orange_pixels = 0;
    for y in 0..176 {
        for x in 0..280 {
            let index = (top + y) * hover.width() as usize + left + x;
            let pixel = hover.as_slice()[index];
            if (128..152).contains(&x) && (16..40).contains(&y) {
                if pixel.r > pixel.g.saturating_add(45) && pixel.r > 115 {
                    orange_pixels += 1;
                }
            } else {
                assert_eq!(
                    pixel,
                    idle.as_slice()[index],
                    "Only the import icon changes on hover"
                );
            }
        }
    }
    assert!(orange_pixels > 15);
}

#[test]
fn designer_image_popover_highlights_supported_drops_and_keeps_the_prompt() -> Result<()> {
    let clock = Rc::new(Cell::default());
    let (ui, window) = timed_test_window(clock.clone())?;
    let store = ui.global::<Store>();
    store.set_page(1);
    store.set_connected(true);
    store.set_document_open(true);
    store.set_document_name("Classic".into());
    let pointer = Rc::new(Cell::new((-1.0, -1.0)));
    let pos = pointer.clone();
    ui.on_file_pointer(move || pos.get());
    let actions = Rc::new(RefCell::new(Vec::new()));
    let recorded = actions.clone();
    store.on_action(move |name, value| recorded.borrow_mut().push((name, value)));
    ui.show()?;
    ui.window().take_snapshot()?;
    click(&ui, 544.0, 730.0);
    let center = store.get_menu_x() as usize;
    let bottom = store.get_menu_y() as usize;
    assert!((480..560).contains(&center) && (680..710).contains(&bottom));
    snapshot(&window, "designer-image-import.png")?;
    let idle = ui.window().take_snapshot()?;
    pointer.set((center as f32, bottom as f32 - 80.0));
    ui.invoke_file_dropped("preset.json".into(), false);
    assert!(actions.borrow().is_empty());
    ui.set_dragging_import_file(true);
    clock.set(clock.get() + Duration::from_millis(50));
    slint::platform::update_timers_and_animations();
    let hover = ui.window().take_snapshot()?;
    assert_import_icon_hover(&idle, &hover, center - 140, bottom - 176);
    snapshot(&window, "designer-image-import-hover.png")?;
    pointer.set((50.0, 50.0));
    ui.invoke_file_dropped("outside.jpg".into(), true);
    assert!(actions.borrow().is_empty());
    pointer.set((center as f32, bottom as f32 - 80.0));
    ui.set_dragging_import_file(false);
    ui.invoke_file_dropped("layer.PNG".into(), true);
    click(&ui, 544.0, 730.0);
    key(&ui, Key::Return);
    assert_eq!(
        *actions.borrow(),
        [
            ("drop-image".into(), "layer.PNG".into()),
            ("add-image".into(), "".into())
        ]
    );
    ui.hide()?;
    Ok(())
}

#[test]
fn file_preview_only_commits_on_import() -> Result<()> {
    let (ui, _window) = timed_test_window(Rc::new(Cell::default()))?;
    let mut app = test_support::app(&ui);
    let (client, commands) = Client::recording_for_test();
    app.client = client;
    let store = ui.global::<Store>();
    store.set_connected(true);
    for action in ["modal-cancel", "modal-confirm", "rename", "capture"] {
        let token = Id::new_v4();
        if action == "capture" {
            app.capture = Some((Capture::New(token), InputSource::Controller));
        }
        let result = app.event(Event::Engine(
            0,
            client::Event::Completed {
                tag: "import".into(),
                revision: 0,
                reply: Reply::ImportPreview {
                    token,
                    name: "Mint".into(),
                    width: 1,
                    height: 1,
                    pixels: vec![0, 255, 0, 255],
                },
            },
        ));
        if action == "capture" {
            assert!(result.is_err());
            assert!(app.capture.is_some());
            assert_eq!(store.get_modal_kind(), 0);
            assert!(
                matches!(&commands()[..], [Command::DiscardStaging {token:id}] if *id == token)
            );
            continue;
        }
        result?;
        assert_eq!(store.get_modal_text(), "Mint");
        assert_eq!(store.get_modal_confirm(), "Import");
        assert_eq!(store.get_code_preview().size().width, 1);
        assert!(commands().is_empty());
        if action == "rename" {
            for invalid in ["", "   ", "a\tb", &"x".repeat(81)] {
                app.action("modal-confirm", invalid)?;
                assert_eq!(store.get_modal_kind(), 7);
                assert!(!store.get_modal_message().is_empty());
                assert!(commands().is_empty());
            }
            app.action("modal-confirm", "  New Mint  ")?;
        } else {
            if action == "modal-cancel" {
                store.set_modal_text("Discard me".into());
            }
            app.action(action, &store.get_modal_text())?;
        }
        let sent = commands();
        match &sent[..] {
            [
                Command::CommitStaging {
                    token: id,
                    import_name,
                },
            ] if *id == token => {
                assert_ne!(action, "modal-cancel");
                assert_eq!(
                    import_name.as_deref(),
                    (action == "rename").then_some("New Mint")
                );
            }
            [Command::DiscardStaging { token: id }] if *id == token => {
                assert_eq!(action, "modal-cancel")
            }
            _ => panic!("unexpected import action"),
        }
        assert_eq!(store.get_modal_kind(), 0);
    }
    Ok(())
}

#[test]
fn pasted_code_previews_before_saving_and_discards_cancelled_results() -> Result<()> {
    let (ui, window) = timed_test_window(Rc::new(Cell::default()))?;
    let mut app = test_support::app(&ui);
    let (client, commands) = Client::recording_for_test();
    app.client = client;
    ui.global::<Store>().set_connected(true);
    ui.show()?;
    assert!(app.preview_game_code("unrelated clipboard text").is_err());
    app.preview_game_code("0;P;0b;0;1b;0;d;1;z;3;c;5")?;
    let Modal::ImportCode(first) = &app.modal else {
        panic!("expected preview")
    };
    let first_id = first.id;
    app.action("modal-confirm", "")?;
    assert!(commands().is_empty());
    app.action("modal-cancel", "")?;
    app.preview_game_code("CSGO-Cn37R-YE7vo-pLCAL-aURmZ-z6zkG")?;
    let Modal::ImportCode(second) = &app.modal else {
        panic!("expected preview")
    };
    let second_id = second.id;
    let raster = crosshair_renderer::Renderer::new()?
        .render(second, 1.0, &|_| anyhow::bail!("unexpected asset"))?;
    for id in [first_id, second_id] {
        app.event(Event::Preview(preview::Event::CodePreview {
            id,
            result: Ok(raster.thumbnail(96, 1.0)?),
        }))?;
        assert_eq!(
            ui.global::<Store>().get_code_preview().size().width > 0,
            id == second_id
        );
    }
    let store = ui.global::<Store>();
    assert_eq!(store.get_modal_text(), "CS2 crosshair");
    snapshot(&window, "import-rename.png")?;
    click(&ui, 736., 304.);
    key(&ui, "!");
    assert_eq!(store.get_modal_text(), "CS2 crosshair!");
    app.action("modal-confirm", &store.get_modal_text())?;
    assert!(
        matches!(&commands()[..], [Command::AddPreset { preset }] if preset.name == "CS2 crosshair!" && preset.layers.len() == 2)
    );
    Ok(())
}

#[test]
fn dropped_files_follow_the_active_import_target() -> Result<()> {
    let (ui, _window) = timed_test_window(Rc::new(Cell::default()))?;
    let store = ui.global::<Store>();
    let actions = Rc::new(RefCell::new(Vec::new()));
    let recorded = actions.clone();
    store.on_action(move |name, value| recorded.borrow_mut().push((name, value)));
    store.set_browsing(true);
    ui.invoke_file_dropped("preset.json".into(), true);
    store.set_browsing(false);
    store.set_modal_kind(2);
    ui.invoke_file_dropped("preset.json".into(), true);
    store.set_modal_kind(0);
    store.set_page(1);
    ui.invoke_file_dropped("layer.png".into(), true);
    assert_eq!(
        *actions.borrow(),
        [("drop-image".into(), "layer.png".into())]
    );

    let mut app = test_support::app(&ui);
    let (client, _commands) = Client::recording_for_test();
    app.client = client;
    app.action("import", "preset.JSON")?;
    app.action("import", "preset.crosshair")?;
    let error = app.action("import", "layer.png").unwrap_err();
    assert!(error.to_string().contains(".json or .crosshair"));
    Ok(())
}

#[test]
fn action_shortcut_fields_and_clear_buttons_follow_hover_and_focus() -> Result<()> {
    let (ui, window) = timed_test_window(Rc::new(Cell::default()))?;
    let store = ui.global::<Store>();
    store.set_connected(true);
    store.set_page(2);
    let mut app = test_support::app(&ui);
    app.state.profiles[0].actions.controller.fire = Some(GamepadControl::RightTrigger);
    app.refresh_bindings();
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    store.on_action(move |action, value| {
        recorded
            .borrow_mut()
            .push((action.to_string(), value.to_string()));
    });
    let capture_right = Rc::new(Cell::new(0.0));
    let right_edge = capture_right.clone();
    store.on_capture_region(move |x, _, width, _| right_edge.set(x + width));
    ui.show()?;

    for width in [1280.0, 960.0] {
        ui.window().set_size(slint::LogicalSize::new(width, 800.0));
        let right = width - 24.0;
        let column_width = (width - 106.0) * 0.26;
        let move_to = |x, y| pointer(&ui, 1, x, y);
        // Sample the field and clear button backgrounds, away from the text and icon.
        let backgrounds = |edge: f32, y: usize| -> Result<_> {
            let frame = ui.window().take_snapshot()?;
            Ok([edge - 60.0, edge - 24.0]
                .map(|x| frame.as_slice()[(y + 10) * frame.width() as usize + x as usize]))
        };
        let keyboard = right - column_width;
        move_to(1.0, 1.0);
        let idle = backgrounds(keyboard, 341)?;
        assert_eq!(idle[0], idle[1]);
        move_to(keyboard - 70.0, 341.0);
        let hovered = backgrounds(keyboard, 341)?;
        assert_ne!(hovered[0], idle[0]);
        assert_eq!(hovered[0], hovered[1]);
        assert_eq!(backgrounds(right, 341)?, idle);
        move_to(keyboard - 24.0, 341.0);
        assert_ne!(backgrounds(keyboard, 341)?[0], idle[0]);
        events.borrow_mut().clear();
        click(&ui, keyboard - 24.0, 341.0);
        assert_eq!(*events.borrow(), [("clear-keyboard".into(), "fire".into())]);
        move_to(right - 70.0, 341.0);
        assert_eq!(backgrounds(keyboard, 341)?, idle);
        assert_eq!(backgrounds(right, 341)?, hovered);

        // Tab from the recording field onto its clear button with the pointer elsewhere.
        click(&ui, right - 70.0, 341.0);
        move_to(1.0, 1.0);
        assert_eq!(backgrounds(right, 341)?, idle);
        key(&ui, Key::Tab);
        let focused = backgrounds(right, 341)?;
        assert_ne!(focused[0], idle[0]);
        assert_ne!(focused[1], idle[1]);
        assert_ne!(focused[0], focused[1]);
        let theme = ui.global::<crate::Theme>();
        theme.set_system_accent(slint::Color::from_rgb_u8(255, 255, 0));
        theme.set_system_background(slint::Color::from_rgb_u8(0, 0, 0));
        theme.set_system_text(slint::Color::from_rgb_u8(255, 255, 255));
        theme.set_high_contrast(true);
        let focused_clear = backgrounds(right, 341)?[1];
        let accent = theme.get_accent();
        assert_eq!(
            [focused_clear.r, focused_clear.g, focused_clear.b],
            [accent.red(), accent.green(), accent.blue()]
        );
        theme.set_high_contrast(false);
        events.borrow_mut().clear();
        key(&ui, Key::Return);
        assert_eq!(
            *events.borrow(),
            [("clear-controller".into(), "fire".into())]
        );

        // Movement reveals only the hovered direction. An empty action only records.
        let center = movement_binding_x(width, 0);
        let next = movement_binding_x(width, 1);
        move_to(center, 527.0);
        let frame = ui.window().take_snapshot()?;
        let fill = |x: f32| frame.as_slice()[537 * frame.width() as usize + x as usize];
        assert_eq!(fill(center), hovered[0]);
        assert_eq!(fill(next), idle[0]);
        click(&ui, center, 527.0);
        store.set_capture_id("forward".into());
        let clear_x = movement_clear_x(&ui, center, 527, 26)?;
        assert!(clear_x - 16.0 >= capture_right.get());
        store.set_capture_id("".into());
        move_to(1.0, 1.0);
        if width == 1280.0 {
            snapshot(&window, "movement-grid.png")?;
        }
        events.borrow_mut().clear();
        // Both sides of an empty controller cell record, including its unused clear slot.
        for x in [center - 40.0, (center + next) / 2.0 + 8.0] {
            click(&ui, x, 565.0);
            assert_eq!(
                *events.borrow(),
                [("capture-controller".into(), "forward".into())]
            );
            events.borrow_mut().clear();
        }
        click(&ui, right - 24.0, 233.0);
        assert_eq!(
            *events.borrow(),
            [("capture-controller".into(), "global".into())]
        );
    }
    ui.global::<crate::Theme>().set_text_scale(2.0);
    snapshot(&window, "movement-grid-unbound-large-text.png")?;
    // At minimum width, each empty cell must fit the same "Unbound" label as Aim.
    let frame = ui.window().take_snapshot()?;
    let stride = frame.width() as usize;
    let text_width = |x: usize, y: usize| {
        let rows = &frame.as_slice()[y * stride..(y + 29) * stride];
        let mut ink =
            (x..x + 120).filter(|&col| rows.chunks_exact(stride).any(|row| row[col] != row[x]));
        let first = ink.next().expect("visible binding text");
        ink.next_back().unwrap_or(first) - first + 1
    };
    let aim_width = text_width(752, 286);
    for column in 0..4 {
        let x = movement_binding_x(960.0, column) as usize - 64;
        assert!(text_width(x, 583).abs_diff(aim_width) <= 1);
    }
    ui.hide()?;
    Ok(())
}

fn thumbnail_event(preset: &Preset) -> Event {
    colored_thumbnail(preset, 255)
}

fn colored_thumbnail(preset: &Preset, red: u8) -> Event {
    let pixel = |red| crosshair_renderer::Raster {
        width: 1,
        height: 1,
        origin: [0, 0],
        pixels: vec![red, 0, 0, 255],
    };
    Event::Preview(preview::Event::Thumbnail {
        id: preset.id,
        revision: preset.revision,
        raster: Arc::new(pixel(red)),
        thumbnail: pixel(red / 2),
    })
}

#[test]
fn thumbnail_delivery_preserves_models_and_updates_each_order_in_place() -> Result<()> {
    let ui = test_support::test_window();
    let store = ui.global::<Store>();
    let mut app = test_support::app(&ui);
    app.state.presets[0].name = "Zulu".into();
    app.state.presets[0].revision = 7;
    let target = app.state.presets[0].clone();
    store.set_sort(1);
    store.set_library_columns(2);
    store.set_selector_favorites(true);
    app.refresh_library();
    let saved = store.get_preset_thumbnails();
    let selector = store.get_selector_presets();
    let cards = store.get_presets();
    let groups = store.get_preset_groups();
    let last = groups.row_data(1).unwrap().items;
    let mut expected = cards.iter().collect::<Vec<_>>();
    assert_eq!(expected[2].id, target.id.to_string());
    assert!(expected[2].favorite && expected[2].selected);

    app.event(thumbnail_event(&target))?;
    let (revision, image, small) = &app.thumbnails[&target.id];
    assert_eq!(*revision, 7);
    assert_eq!(
        image.to_rgba8_premultiplied().unwrap().as_bytes(),
        [255, 0, 0, 255]
    );
    assert_eq!(store.get_active_thumbnail(), *small);
    expected[2].thumbnail = image.clone();
    assert_eq!(store.get_preset_thumbnails(), saved);
    assert_eq!(store.get_selector_presets(), selector);
    assert_eq!(store.get_presets(), cards);
    assert_eq!(store.get_preset_groups(), groups);
    assert_eq!(groups.row_data(1).unwrap().items, last);
    assert_eq!(cards.iter().collect::<Vec<_>>(), expected);
    assert_eq!(last.row_data(0).unwrap(), expected[2]);
    assert_eq!(selector.row_data(0).unwrap(), expected[2]);
    assert_eq!(saved.row_data(0).unwrap(), *image);
    assert_eq!(saved.row_data(2).unwrap(), slint::Image::default());
    Ok(())
}

#[test]
fn thumbnail_delivery_tracks_recovered_order_hidden_rows_and_browse() -> Result<()> {
    let ui = test_support::test_window();
    let store = ui.global::<Store>();
    let mut app = test_support::app(&ui);
    let (client, _commands) = Client::recording_for_test();
    app.client = client;
    app.palette = crate::features::presets::presets();
    app.browse = crate::features::browse::presets();
    store.set_selector_search("Wide".into());
    store.set_browsing(true);

    let saved = app.state.presets[0].clone();
    app.state.profiles[0].actions.aim_action = AimAction::TogglePreset { preset: saved.id };
    app.action("preset-keybind", &saved.id.to_string())?;
    app.refresh_preset_models();
    assert_eq!(store.get_aim_target_index(), 0);
    assert_eq!(store.get_target_index(), 0);
    app.document.open(saved.clone())?;
    let mut state = app.state.clone();
    state.revision += 1;
    let late = state.presets.remove(1);
    state.presets.swap(0, 1);
    app.event(Event::Preview(preview::Event::Recovered {
        epoch: app.connection_epoch,
        original: saved.clone(),
        changed: saved.clone(),
        state,
        action: preview::RecoveryAction::Reapply,
    }))?;
    let cards = store.get_presets();
    let before = cards.iter().collect::<Vec<_>>();
    app.event(thumbnail_event(&late))?;
    assert!(!app.thumbnails.contains_key(&late.id));
    app.event(thumbnail_event(&saved))?;
    app.event(thumbnail_event(&app.palette[1]))?;
    let images = store.get_preset_thumbnails();
    assert_eq!(store.get_aim_target_index(), 1);
    assert_eq!(store.get_target_index(), 1);
    assert_eq!(store.get_preset_names().row_data(1).unwrap(), saved.name);
    assert_eq!(store.get_pending_shortcut(), "new-shortcut");
    assert_eq!(images.row_count(), 2);
    assert_eq!(images.row_data(0).unwrap(), slint::Image::default());
    assert_eq!(images.row_data(1).unwrap(), app.thumbnails[&saved.id].1);
    assert_eq!(
        store.get_selector_presets().row_data(0).unwrap().thumbnail,
        slint::Image::default()
    );
    assert_eq!(
        store.get_layer_presets().row_data(1).unwrap().thumbnail,
        app.thumbnails[&app.palette[1].id].1
    );
    assert_eq!(cards.iter().collect::<Vec<_>>(), before);

    app.event(thumbnail_event(&app.browse[1]))?;
    let group = store.get_preset_groups().row_data(0).unwrap();
    assert_eq!(
        cards.row_data(1).unwrap().thumbnail,
        app.thumbnails[&app.browse[1].id].1
    );
    assert_eq!(group.items.row_data(1), cards.row_data(1));
    let hidden = app.browse.last().unwrap().clone();
    assert!(!app.browse_previews().any(|preset| preset.id == hidden.id));
    for mut preset in [hidden, app.palette[1].clone()] {
        app.event(thumbnail_event(&preset))?;
        let cached = app.thumbnails[&preset.id].clone();
        preset.revision += 1;
        app.event(colored_thumbnail(&preset, 32))?;
        assert_eq!(app.thumbnails[&preset.id], cached);
    }
    app.action("library-tab", "saved")?;
    assert_eq!(
        store.get_presets().row_data(1).unwrap().thumbnail,
        app.thumbnails[&saved.id].1
    );
    Ok(())
}

#[test]
fn thumbnail_delivery_uses_new_order_after_open_or_image_import_fails() -> Result<()> {
    let ui = test_support::test_window();
    let store = ui.global::<Store>();
    let mut app = test_support::app(&ui);
    let (client, _commands) = Client::recording_for_test();
    app.client = client;
    let target = app.state.presets[0].clone();
    let other = app.state.presets[1].clone();
    app.state.profiles[0].bindings.push(Binding::new(
        InputChord::key(0x24),
        BindingAction::SelectPreset { preset: target.id },
    ));
    app.refresh_preset_models();
    app.event(thumbnail_event(&other))?;
    let bindings = store.get_bindings();
    store.set_document_name("Uncommitted name".into());

    for (index, message) in [
        (1, "This crosshair no longer exists"),
        (0, "Image import no longer has a target"),
    ] {
        let previous = app.state.clone();
        let old = previous.preset(target.id).unwrap();
        let cached = app.thumbnails.get(&target.id).cloned();
        let mut reordered = previous.clone();
        reordered.revision += 1;
        reordered.presets.swap(0, 1);
        reordered.presets[index].revision += 1;
        let current = reordered.presets[index].clone();
        if index == 1 {
            app.open_after_refresh = Some(Id::new_v4());
        } else {
            app.image_ready = Some((Id::new_v4(), 16, 16));
        }
        let error = app
            .event(Event::Engine(0, client::Event::State(reordered)))
            .unwrap_err();
        assert_eq!(error.to_string(), message);
        let request = app.preview.take_request_for_test();
        assert!(request.document.is_none());
        assert!(request.presets.contains(&current));
        assert!(!request.presets.contains(&other));
        app.event(colored_thumbnail(old, 64))?;
        assert_eq!(app.thumbnails.get(&target.id), cached.as_ref());
        let placeholder = cached.map(|(_, image, _)| image).unwrap_or_default();
        assert_eq!(
            store.get_preset_thumbnails().row_data(index).unwrap(),
            placeholder
        );
        app.event(colored_thumbnail(&current, 128 + index as u8))?;
        let delivered = app.thumbnails[&target.id].clone();
        assert_eq!(delivered.0, current.revision);
        assert_ne!(delivered.1, placeholder);
        app.event(colored_thumbnail(old, 32))?;
        app.event(Event::Engine(0, client::Event::State(previous)))?;
        assert_eq!(app.thumbnails[&target.id], delivered);
        assert_eq!(store.get_active_thumbnail(), delivered.2);

        assert_eq!(store.get_document_name(), "Uncommitted name");
        assert_eq!(store.get_bindings(), bindings);
        let shortcut = bindings.iter().find(|row| row.shortcut).unwrap();
        assert_eq!(shortcut.target_index as usize, index);
        let images = store.get_preset_thumbnails();
        assert_eq!(
            images.row_data(index).unwrap(),
            app.thumbnails[&target.id].1
        );
        assert_eq!(
            images.row_data(1 - index).unwrap(),
            app.thumbnails[&other.id].1
        );
        let card = store.get_presets().row_data(index).unwrap();
        assert_eq!(card.id, target.id.to_string());
        assert_eq!(card.thumbnail, app.thumbnails[&target.id].1);
    }
    Ok(())
}

#[test]
fn delayed_recovery_keeps_newer_order_conflicts_and_deletions() -> Result<()> {
    let ui = test_support::test_window();
    let store = ui.global::<Store>();
    let mut app = test_support::app(&ui);
    let (client, _commands) = Client::recording_for_test();
    app.client = client;
    let original = app.state.presets[0].clone();
    app.document.open(original.clone())?;
    app.document.dirty = true;
    let old = app.state.clone();
    let recovered = |epoch, action| {
        Event::Preview(preview::Event::Recovered {
            epoch,
            original: original.clone(),
            changed: original.clone(),
            state: old.clone(),
            action,
        })
    };
    let mut current = old.clone();
    current.revision += 1;
    current.presets.swap(0, 1);
    current.presets[1].name = "Newer".into();
    current.presets[1].revision += 1;
    current.profiles[0].actions.aim_action = AimAction::TogglePreset {
        preset: original.id,
    };
    app.event(Event::Engine(0, client::Event::State(current.clone())))?;
    for action in [
        preview::RecoveryAction::Save,
        preview::RecoveryAction::Reapply,
    ] {
        let error = app.event(recovered(0, action)).unwrap_err();
        assert!(error.to_string().contains("saved crosshair changed"));
        assert!(app.document.conflict);
        assert!(!app.save_requested);
        assert_eq!(app.document.draft.as_ref(), Some(&original));
        assert_eq!(app.state, current);
    }

    // On retry the worker sees the new design. A later reorder alone is safe.
    let retry = current.clone();
    current.revision += 1;
    current.presets.swap(0, 2);
    app.event(Event::Engine(0, client::Event::State(current.clone())))?;
    let names = store.get_preset_names();
    app.event(Event::Preview(preview::Event::Recovered {
        epoch: 0,
        original: original.clone(),
        changed: original.clone(),
        state: retry,
        action: preview::RecoveryAction::Reapply,
    }))?;
    assert!(!app.document.conflict);
    assert!(app.save_requested);
    assert_eq!(app.state, current);
    assert_eq!(
        app.document.draft.as_ref().unwrap().revision,
        current.presets[1].revision
    );
    assert_eq!(store.get_preset_names(), names);
    assert_eq!(names.row_data(1).unwrap(), "Newer");
    assert_eq!(store.get_aim_target_index(), 1);

    current.revision += 1;
    current.presets.remove(1);
    current.profiles[0].selected_preset = current.presets[0].id;
    current.profiles[0].actions.aim_action = AimAction::default();
    app.event(Event::Engine(0, client::Event::State(current)))?;
    let error = app
        .event(recovered(0, preview::RecoveryAction::Reapply))
        .unwrap_err();
    assert!(error.to_string().contains("was deleted"));
    app.event(recovered(
        0,
        preview::RecoveryAction::Export {
            destination: "draft.png".into(),
            format: DraftFormat::Png,
        },
    ))?;
    assert!(app.state.preset(original.id).is_none());
    assert_eq!(store.get_preset_names().row_count(), 2);
    let error = app
        .event(recovered(1, preview::RecoveryAction::Reapply))
        .unwrap_err();
    assert!(error.to_string().contains("connection changed"));
    Ok(())
}

#[test]
fn saved_card_actions_hide_after_favorite_clicks_and_show_for_keyboard_focus() -> Result<()> {
    use slint::Model;

    let (ui, _window) = timed_test_window(Rc::new(Cell::default()))?;
    let store = ui.global::<Store>();
    store.set_connected(true);
    let rows = Rc::new(slint::VecModel::from(vec![PresetRow {
        id: "saved".into(),
        name: "Saved crosshair".into(),
        ..Default::default()
    }]));
    store.set_presets(rows.clone().into());
    store.set_preset_groups(
        Rc::new(slint::VecModel::from(vec![PresetGroup {
            items: rows.clone().into(),
        }]))
        .into(),
    );
    let saved = rows.clone();
    store.on_action(move |action, id| {
        if action == "favorite" && id == "saved" {
            let mut row = saved.row_data(0).unwrap();
            row.favorite = !row.favorite;
            saved.set_row_data(0, row);
        }
    });
    ui.show()?;

    let move_to = |x, y| pointer(&ui, 1, x, y);
    let icons = || -> Result<[bool; 2]> {
        let frame = ui.window().take_snapshot()?;
        let stride = frame.width() as usize;
        // Check the star and trash glyphs, independently of the card's background.
        Ok([279, 471].map(|x| {
            (204..222).any(|y| {
                frame.as_slice()[y * stride + x - 9..y * stride + x + 9]
                    .iter()
                    .any(|p| p.r > 110)
            })
        }))
    };
    for favorite in [true, false] {
        move_to(279.0, 213.0);
        assert_eq!(icons()?, [true, true]);
        click(&ui, 279.0, 213.0);
        assert_eq!(rows.row_data(0).unwrap().favorite, favorite);
        move_to(700.0, 450.0);
        assert_eq!(icons()?, [false, false]);
    }
    key(&ui, Key::Tab);
    assert_eq!(icons()?, [true, true]);
    click(&ui, 350.0, 250.0);
    move_to(700.0, 450.0);
    assert_eq!(icons()?, [false, false]);
    ui.hide()?;
    Ok(())
}

#[test]
fn profile_picker_leaves_a_gap_between_selectable_rows() -> Result<()> {
    let (ui, window) = timed_test_window(Rc::new(Cell::default()))?;
    let store = ui.global::<Store>();
    store.set_connected(true);
    store.set_profiles(
        Rc::new(slint::VecModel::from(vec![
            "Default".into(),
            "Practice".into(),
        ]))
        .into(),
    );
    let selected = Rc::new(Cell::new(None));
    let result = selected.clone();
    store.on_action(move |action, value| {
        if action == "select-profile" {
            result.set(value.parse::<usize>().ok());
        }
    });
    ui.show()?;
    click(&ui, 910.0, 24.0);
    pointer(&ui, 1, 950.0, 133.0);
    snapshot(&window, "profile-picker-spacing.png")?;
    let frame = ui.window().take_snapshot()?;
    let pixel = |y: usize| frame.as_slice()[y * frame.width() as usize + 950];
    assert_ne!(pixel(113), pixel(114));
    assert!((115..118).all(|y| pixel(y) == pixel(114)));
    assert_ne!(pixel(118), pixel(117));
    click(&ui, 950.0, 116.0);
    assert_eq!(selected.get(), None);
    click(&ui, 950.0, 133.0);
    assert_eq!(selected.get(), Some(1));

    // Keyboard navigation scrolls the last eight profiles into view.
    let profiles = (1..=10)
        .map(|n| format!("Profile {n}").into())
        .collect::<Vec<_>>();
    store.set_profiles(Rc::new(slint::VecModel::from(profiles)).into());
    click(&ui, 910.0, 24.0);
    key(&ui, Key::End);
    key(&ui, Key::UpArrow);
    click(&ui, 950.0, 336.0);
    assert_eq!(selected.get(), Some(9));
    ui.hide()?;
    Ok(())
}

#[test]
fn library_tabs_sort_picker_and_browse_actions_are_independent() -> Result<()> {
    let clock = Rc::new(Cell::default());
    let (ui, window) = timed_test_window(clock.clone())?;
    let file_pointer = Rc::new(Cell::new((-1.0, -1.0)));
    let pos = file_pointer.clone();
    ui.on_file_pointer(move || pos.get());
    let store = ui.global::<Store>();
    store.set_connected(true);
    store.on_commit_focused_input(slint::platform::update_timers_and_animations);
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    let weak = ui.as_weak();
    store.on_action(move |action, value| {
        recorded
            .borrow_mut()
            .push((action.to_string(), value.to_string()));
        let ui = weak.upgrade().unwrap();
        let store = ui.global::<Store>();
        match action.as_str() {
            "sort" => store.set_sort(value.parse().unwrap()),
            "library-tab" => {
                store.set_browsing(value == "browse");
                store.set_search("".into());
            }
            "search" => store.set_search(value),
            "library-columns" => store.set_library_columns(value.parse().unwrap()),
            _ => {}
        }
    });
    ui.show()?;
    click(&ui, 28.0, 637.0);
    click(&ui, 28.0, 681.0);
    click(&ui, 28.0, 725.0);
    key(&ui, Key::Return);
    click(&ui, 28.0, 769.0);
    assert!(events.borrow().ends_with(&[
        ("navigate".into(), "3".into()),
        ("navigate".into(), "4".into()),
        ("discord".into(), "".into()),
        ("discord".into(), "".into()),
        ("github".into(), "".into()),
    ]));
    events.borrow_mut().clear();
    click(&ui, 1180.0, 130.0);
    pointer(&ui, 1, 1210.0, 207.0);
    snapshot(&window, "sort-picker-spacing.png")?;
    let frame = ui.window().take_snapshot()?;
    let pixel = |y: usize| frame.as_slice()[y * frame.width() as usize + 1210];
    assert_ne!(pixel(188), pixel(189));
    assert!((190..193).all(|y| pixel(y) == pixel(189)));
    assert_ne!(pixel(193), pixel(192));
    click(&ui, 1210.0, 190.0);
    assert!(
        events.borrow().is_empty(),
        "The row gap must not select a sort order"
    );
    key(&ui, Key::DownArrow);
    key(&ui, Key::Return);
    assert_eq!(store.get_sort(), 1, "events: {:?}", events.borrow());
    assert!(events.borrow().contains(&("sort".into(), "1".into())));
    // Manual reordering can change the mode after the picker has been used.
    store.set_sort(0);
    click(&ui, 1180.0, 130.0);
    key(&ui, Key::DownArrow);
    key(&ui, Key::Return);
    assert_eq!(store.get_sort(), 1);
    click(&ui, 1180.0, 130.0);
    key(&ui, Key::End);
    key(&ui, Key::Return);
    assert_eq!(store.get_sort(), 2);
    click(&ui, 200.0, 130.0);
    key(&ui, "x");
    assert_eq!(store.get_search(), "x");
    click(&ui, 330.0, 80.0);
    assert!(store.get_browsing(), "events: {:?}", events.borrow());
    click(&ui, 200.0, 130.0);
    key(&ui, "s");
    assert_eq!(
        store.get_search(),
        "s",
        "Switching tabs must clear the visible search field too"
    );
    store.set_search("".into());
    slint::platform::update_timers_and_animations();

    let mut renderer = crosshair_renderer::Renderer::new()?;
    let catalog = crate::features::browse::presets();
    let rows = crosshair_core::browse::section(&catalog, 0)
        .iter()
        .map(|p| {
            let raster = renderer.render(p, 1.0, &|_| anyhow::bail!("Unexpected image"))?;
            let pixels = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                &raster.pixels,
                raster.width,
                raster.height,
            );
            Ok(PresetRow {
                id: p.id.to_string().into(),
                name: p.name.clone().into(),
                thumbnail: slint::Image::from_rgba8_premultiplied(pixels),
                ..Default::default()
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let columns = store.get_library_columns() as usize;
    store.set_presets(Rc::new(slint::VecModel::from(rows.clone())).into());
    store.set_preset_groups(
        Rc::new(slint::VecModel::from(
            rows.chunks(columns)
                .map(|rows| PresetGroup {
                    items: Rc::new(slint::VecModel::from(rows.to_vec())).into(),
                })
                .collect::<Vec<_>>(),
        ))
        .into(),
    );
    events.borrow_mut().clear();
    click(&ui, 378.0, 246.0);
    assert_eq!(
        *events.borrow(),
        [("equip-browse".into(), rows[0].id.to_string())]
    );
    for trigger in [Key::Return, Key::Space] {
        events.borrow_mut().clear();
        key(&ui, trigger);
        assert_eq!(
            *events.borrow(),
            [("equip-browse".into(), rows[0].id.to_string())]
        );
    }
    events.borrow_mut().clear();
    store.set_browse_saving(true);
    key(&ui, Key::Return);
    assert!(
        events.borrow().is_empty(),
        "Saving must not queue duplicate requests"
    );
    store.set_browse_saving(false);
    store.set_connected(false);
    click(&ui, 378.0, 246.0);
    key(&ui, Key::Return);
    assert!(
        events.borrow().is_empty(),
        "Disconnected cards cannot equip"
    );
    store.set_connected(true);
    key(&ui, Key::F2);
    key(&ui, Key::Delete);
    assert!(
        events.borrow().is_empty(),
        "Built-ins cannot be renamed or deleted"
    );
    click(&ui, 465.0, 213.0);
    assert_eq!(
        *events.borrow(),
        [("save-browse".into(), rows[0].id.to_string())]
    );
    let mut app = test_support::app(&ui);
    let (client, commands) = Client::recording_for_test();
    app.client = client;
    app.browse = crate::features::browse::presets();
    let id = rows[0].id.as_str();
    let tag = format!("save-browse:{id}");
    app.action("save-browse", id)?;
    assert!(
        matches!(&commands()[..], [Command::AddPreset { preset }] if preset.id.to_string() == id)
    );
    assert!(store.get_browse_saving());
    assert!(store.get_browse_saved().is_empty());
    app.event(Event::Engine(
        0,
        client::Event::Failed {
            tag: tag.clone(),
            message: "Save failed".into(),
            conflict: false,
        },
    ))?;
    assert!(!store.get_browse_saving());
    assert!(store.get_browse_saved().is_empty());
    store.set_error("".into());

    app.action("save-browse", id)?;
    app.event(Event::Engine(
        0,
        client::Event::Completed {
            tag,
            revision: app.state.revision + 1,
            reply: Reply::Created { id: Id::new_v4() },
        },
    ))?;
    assert_eq!(store.get_browse_saved(), id);
    assert!(!store.get_browse_saving());
    events.borrow_mut().clear();
    click(&ui, 465.0, 213.0);
    assert!(
        events.borrow().is_empty(),
        "The checkmark only confirms the save"
    );

    pointer(&ui, 0, 465.0, 213.0);
    clock.set(Duration::from_millis(1500));
    slint::platform::update_timers_and_animations();
    assert!(store.get_browse_saved().is_empty());
    pointer(&ui, 2, 465.0, 213.0);
    assert!(
        events.borrow().is_empty(),
        "A click that began on the checkmark must not save"
    );

    click(&ui, 465.0, 213.0);
    assert_eq!(*events.borrow(), [("save-browse".into(), id.into())]);
    snapshot(&window, "browse.png")?;
    events.borrow_mut().clear();
    click(&ui, 150.0, 245.0);
    click(&ui, 150.0, 287.0);
    assert_eq!(
        *events.borrow(),
        [
            ("browse-section".into(), "1".into()),
            ("browse-section".into(), "2".into()),
        ]
    );
    assert_eq!(app.browse_previews().count(), 10);
    app.status.selected_preset = Some(rows[0].id.parse()?);
    for (index, query, count) in [("1", "m0NESY", 44), ("2", "TenZ", 48), ("0", "Shotgun", 10)] {
        app.action("browse-section", index)?;
        assert_eq!(
            app.browse_previews().count(),
            count + usize::from(index != "0")
        );
        assert_eq!(store.get_presets().row_count(), count);
        if index == "1" {
            // The selected row should keep the sidebar's 12px inset on both sides.
            let frame = ui.window().take_snapshot()?;
            let pixel = |x: usize| frame.as_slice()[239 * frame.width() as usize + x];
            let sidebar = pixel(60);
            let selected = pixel(74);
            assert_ne!(sidebar, selected);
            assert_eq!(
                [pixel(68), pixel(69), pixel(224), pixel(225)],
                [sidebar, selected, selected, sidebar]
            );
            window.window().request_redraw();
            snapshot(&window, "browse-counter-strike.png")?;
        }
        app.action("search", &query.to_lowercase())?;
        assert_eq!(store.get_presets().row_count(), 1);
        assert_eq!(store.get_presets().row_data(0).unwrap().name, query);
    }
    assert!(app.action("browse-section", "3").is_err());
    click(&ui, 220.0, 80.0);
    assert!(!store.get_browsing());
    slint::platform::update_timers_and_animations();
    let mut saved = rows[..3].to_vec();
    saved[0].favorite = true;
    store.set_presets(Rc::new(slint::VecModel::from(saved.clone())).into());
    store.set_preset_groups(
        Rc::new(slint::VecModel::from(vec![PresetGroup {
            items: Rc::new(slint::VecModel::from(saved)).into(),
        }]))
        .into(),
    );
    store.set_total_presets(3);
    store.set_favorite_presets(1);
    events.borrow_mut().clear();
    snapshot(&window, "saved.png")?;
    click(&ui, 1135.0, 72.0);
    assert!(events.borrow().is_empty(), "Import first opens the popover");
    snapshot(&window, "library-import.png")?;
    key(&ui, Key::Escape);
    key(&ui, Key::Return);
    key(&ui, Key::Return);
    assert_eq!(*events.borrow(), [("import".into(), "".into())]);
    events.borrow_mut().clear();
    click(&ui, 1135.0, 72.0);
    key(&ui, Key::Tab);
    key(&ui, Key::Return);
    assert_eq!(*events.borrow(), [("paste-game-code".into(), "".into())]);
    events.borrow_mut().clear();
    file_pointer.set((1100.0, 145.0));
    ui.invoke_file_dropped("closed.json".into(), true);
    assert!(events.borrow().is_empty());
    click(&ui, 1135.0, 72.0);
    let idle = ui.window().take_snapshot()?;
    let top = store.get_menu_y() as usize;
    let left = store.get_menu_x() as usize - 280;
    ui.set_dragging_import_file(true);
    clock.set(clock.get() + Duration::from_millis(50));
    slint::platform::update_timers_and_animations();
    let hover = ui.window().take_snapshot()?;
    assert_import_icon_hover(&idle, &hover, left, top);
    snapshot(&window, "library-import-hover.png")?;
    file_pointer.set((650.0, 450.0));
    clock.set(clock.get() + Duration::from_millis(50));
    slint::platform::update_timers_and_animations();
    assert_eq!(ui.window().take_snapshot()?.as_slice(), idle.as_slice());
    ui.invoke_file_dropped("outside.json".into(), true);
    assert!(events.borrow().is_empty());
    file_pointer.set((1100.0, 145.0));
    ui.set_dragging_import_file(false);
    ui.invoke_file_dropped("sample.crosshair".into(), true);
    assert_eq!(
        *events.borrow(),
        [("import".into(), "sample.crosshair".into())]
    );
    events.borrow_mut().clear();
    click(&ui, 1135.0, 72.0);
    click(&ui, 700.0, 450.0);
    assert!(events.borrow().is_empty());
    pointer(&ui, 1, 330.0, 80.0);
    snapshot(&window, "tabs-hover.png")?;
    pointer(&ui, 1, 279.0, 213.0);
    snapshot(&window, "saved-hover.png")?;
    click(&ui, 279.0, 213.0);
    assert_eq!(
        *events.borrow(),
        [("favorite".into(), rows[0].id.to_string())],
        "Favoriting must not activate the card"
    );
    store.set_page(2);
    store.set_preset_thumbnails(
        Rc::new(slint::VecModel::from(vec![rows[0].thumbnail.clone()])).into(),
    );
    let raster = renderer.render(&crate::features::browse::presets()[0], 1.0, &|_| {
        anyhow::bail!("Unexpected image")
    })?;
    store.set_active_thumbnail(preview::image(&raster.thumbnail(24, 1.0)?));
    store.on_scale_thumbnail(preview::scale_thumbnail);
    let mut app = test_support::app(&ui);
    let profile = &mut app.state.profiles[0];
    profile.actions.controller.fire = Some(GamepadControl::RightTrigger);
    profile.actions.controller.reload = Some(GamepadControl::West);
    profile.actions.controller.movement = [
        GamepadControl::LeftStickUp,
        GamepadControl::LeftStickLeft,
        GamepadControl::LeftStickDown,
        GamepadControl::LeftStickRight,
    ]
    .map(Some);
    let mut shortcut = Binding::new(
        InputChord::key(0x24),
        BindingAction::SelectPreset {
            preset: app.state.presets[0].id,
        },
    );
    shortcut.name = "Shotgun".into();
    shortcut.controller = Some(GamepadControl::DPadUp);
    let shortcut_id = shortcut.id.to_string();
    profile.bindings.push(shortcut);
    app.refresh_bindings();
    store.set_profiles(Rc::new(slint::VecModel::from(vec!["Default".into()])).into());
    store.set_visible(true);
    for (width, image) in [(1280.0, "shortcuts.png"), (960.0, "shortcuts-narrow.png")] {
        ui.window().set_size(slint::LogicalSize::new(width, 800.0));
        pointer(&ui, 1, 1.0, 1.0);
        snapshot(&window, image)?;
        let right = width - 24.0;
        let column_width = (width - 106.0) * 0.26;
        let keyboard_edge = right - column_width;
        let controller_edge = right - 44.0;
        let move_to = |x, y| pointer(&ui, 1, x, y);
        let fill_at = |x: f32, y: usize| -> Result<_> {
            let frame = ui.window().take_snapshot()?;
            Ok(frame.as_slice()[y * frame.width() as usize + x as usize])
        };
        let idle = fill_at(controller_edge - 24.0, 777)?;
        move_to(keyboard_edge - 70.0, 341.0);
        let hover = fill_at(keyboard_edge - 60.0, 351)?;
        assert_ne!(hover, idle);
        if width == 1280.0 {
            snapshot(&window, "shortcuts-hover.png")?;
        }
        move_to(controller_edge - 70.0, 767.0);
        assert_eq!(fill_at(controller_edge - 60.0, 777)?, hover);
        assert_eq!(fill_at(controller_edge - 24.0, 777)?, hover);
        assert_eq!(fill_at(right - 22.0, 777)?, idle);
        if width == 1280.0 {
            snapshot(&window, "shortcuts-crosshair-hover.png")?;
        }
        move_to(right - 22.0, 767.0);
        assert_eq!(fill_at(right - 22.0, 777)?, hover);
        assert_eq!(fill_at(controller_edge - 24.0, 777)?, idle);
        if width == 1280.0 {
            snapshot(&window, "shortcuts-delete-hover.png")?;
        }
        events.borrow_mut().clear();
        for x in [
            keyboard_edge - 70.0,
            keyboard_edge - 24.0,
            controller_edge - 70.0,
            controller_edge - 24.0,
            right - 22.0,
        ] {
            move_to(x, 767.0);
            click(&ui, x, 767.0);
        }
        assert_eq!(
            *events.borrow(),
            [
                ("capture".into(), shortcut_id.clone()),
                ("clear-keyboard".into(), shortcut_id.clone()),
                ("capture-controller".into(), shortcut_id.clone()),
                ("clear-controller".into(), shortcut_id.clone()),
                ("binding-remove".into(), shortcut_id.clone()),
            ]
        );
        for (y, record, clear) in [
            (527.0, "capture", "clear-keyboard"),
            (565.0, "capture-controller", "clear-controller"),
        ] {
            let center = movement_binding_x(width, 3);
            let binding_fill = || fill_at(center, y as usize + 10);
            move_to(center, y);
            assert_eq!(binding_fill()?, hover);
            if width == 1280.0 && record == "capture-controller" {
                snapshot(&window, "movement-grid-hover.png")?;
            }
            move_to(1.0, 1.0);
            assert_eq!(binding_fill()?, idle);
            for (i, direction) in ["forward", "left", "backward", "right"]
                .into_iter()
                .enumerate()
            {
                let center = movement_binding_x(width, i);
                move_to(center, y);
                let clear_x = movement_clear_x(&ui, center, y as usize, 26)?;
                events.borrow_mut().clear();
                click(&ui, center, y);
                click(&ui, clear_x, y);
                assert_eq!(
                    *events.borrow(),
                    [
                        (record.into(), direction.into()),
                        (clear.into(), direction.into())
                    ],
                    "Movement controls at width {width}, direction {direction}, row {y}"
                );
            }
        }
    }
    ui.global::<crate::Theme>().set_text_scale(2.0);
    let center = movement_binding_x(960.0, 3);
    pointer(&ui, 1, center, 597.0);
    snapshot(&window, "movement-grid-large-text.png")?;
    let clear_x = movement_clear_x(&ui, center, 597, 34)?;
    events.borrow_mut().clear();
    click(&ui, center, 597.0);
    click(&ui, clear_x, 597.0);
    assert_eq!(
        *events.borrow(),
        [
            ("capture-controller".into(), "right".into()),
            ("clear-controller".into(), "right".into()),
        ]
    );
    ui.global::<crate::Theme>().set_text_scale(1.0);
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    store.set_modal_kind(1);
    store.set_modal_title("Delete crosshair?".into());
    store.set_modal_message("Delete Shotgun from your saved crosshairs?".into());
    store.set_modal_confirm("Delete".into());
    snapshot(&window, "delete-dialog.png")?;
    store.set_modal_title("Save this crosshair?".into());
    store.set_modal_message("Save your edits before closing, or discard them.".into());
    store.set_modal_alternate("Discard".into());
    store.set_modal_confirm("Save".into());
    snapshot(&window, "discard-dialog.png")?;
    ui.window().set_size(slint::LogicalSize::new(960.0, 640.0));
    ui.global::<crate::Theme>().set_text_scale(2.0);
    store.set_modal_kind(0);
    store.set_page(0);
    snapshot(&window, "narrow-large-text.png")?;
    store.set_modal_kind(1);
    snapshot(&window, "discard-large-text.png")?;
    store.set_modal_kind(0);
    store.set_page(3);
    store.set_settings_category(SettingsCategory::Updates);
    store.set_version("0.1.0-alpha.6".into());
    store.set_error("Launch at sign-in requires the installed application".into());
    snapshot(&window, "warning-large-text.png")?;
    ui.global::<crate::Theme>().set_text_scale(1.0);
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    snapshot(&window, "warning-and-updates.png")?;
    events.borrow_mut().clear();
    click(&ui, 1240.0, 71.0);
    assert_eq!(*events.borrow(), [("dismiss-error".into(), "".into())]);
    events.borrow_mut().clear();
    store.set_update_phase(1);
    click(&ui, 980.0, 294.0);
    assert!(
        events.borrow().is_empty(),
        "Changing update channel must wait for active work"
    );
    store.set_update_phase(0);
    click(&ui, 980.0, 294.0);
    assert_eq!(
        *events.borrow(),
        [("allow-prereleases".into(), "true".into())]
    );
    store.set_error("".into());
    store.set_page(1);
    store.set_document_open(true);
    store.set_animate(true);
    store.set_single_selection(true);
    snapshot(&window, "movement-preview-default.png")?;
    ui.window().set_size(slint::LogicalSize::new(960.0, 640.0));
    ui.global::<crate::Theme>().set_text_scale(2.0);
    snapshot(&window, "movement-preview-large-text.png")?;
    ui.hide()?;
    Ok(())
}

#[test]
fn update_download_progress_and_actions_share_a_stable_row() -> Result<()> {
    use crate::features::settings;
    use crosshair_core::protocol::{UpdatePhase::*, UpdateStatus};

    let (ui, window) = pixel_test_window()?;
    let store = ui.global::<Store>();
    store.set_connected(true);
    store.set_page(3);
    store.set_settings_category(SettingsCategory::Updates);
    store.set_version("0.1.0-alpha.7".into());
    store.set_update_version("0.1.0-alpha.8".into());
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    store.on_action(move |action, value| {
        recorded
            .borrow_mut()
            .push((action.to_string(), value.to_string()));
    });
    ui.show()?;
    for (layout, width, height, scale) in [
        ("normal", 1280.0, 800.0, 1.0),
        ("narrow", 960.0, 640.0, 1.0),
        ("large-text", 960.0, 640.0, 2.0),
    ] {
        ui.window().set_size(slint::LogicalSize::new(width, height));
        ui.global::<crate::Theme>().set_text_scale(scale);
        let mut progress_frames = Vec::new();
        for (name, phase, phase_index, downloaded, total, error) in [
            ("available", Available, 3, 0, None, None),
            ("zero", Downloading, 4, 0, Some(8_000_000), None),
            ("half", Downloading, 4, 4_000_000, Some(8_000_000), None),
            ("complete", Downloading, 4, 8_000_000, Some(8_000_000), None),
            (
                "over-total",
                Downloading,
                4,
                9_000_000,
                Some(8_000_000),
                None,
            ),
            ("unknown", Downloading, 4, 4_000_000, None, None),
            ("retry", Failed, 7, 0, None, Some("Download interrupted")),
            ("ready", Ready, 5, 8_000_000, Some(8_000_000), None),
            (
                "installing",
                Installing,
                6,
                8_000_000,
                Some(8_000_000),
                None,
            ),
        ] {
            let status = UpdateStatus {
                phase,
                version: Some("0.1.0-alpha.8".into()),
                downloaded,
                total,
                error: error.map(str::to_owned),
                ..Default::default()
            };
            store.set_update_phase(phase_index);
            store.set_update_progress(total.map_or(0.0, |total| downloaded as f32 / total as f32));
            store.set_update_total(total.is_some());
            store.set_update_status(settings::update_label(&status).into());
            store.set_update_bytes(settings::download_progress(&status).into());
            store.set_update_error(error.unwrap_or_default().into());
            snapshot(&window, &format!("updates-{layout}-{name}.png"))?;
            if phase_index == 4 {
                ui.window().request_redraw();
                let mut pixels = vec![slint::Rgb8Pixel::default(); (width * height) as usize];
                window.draw_if_needed(|renderer| {
                    renderer.render(&mut pixels, width as usize);
                });
                progress_frames.push(pixels);
            }
        }
        let orange = |p: &slint::Rgb8Pixel| (p.r, p.g, p.b) == (249, 115, 22);
        let longest_run = |pixels: &[slint::Rgb8Pixel]| {
            let mut longest = (0, 0, 0);
            for (y, row) in pixels.chunks_exact(width as usize).enumerate().skip(300) {
                let mut start = 0;
                for (x, pixel) in row.iter().enumerate() {
                    if !orange(pixel) {
                        start = x + 1;
                    } else if x + 1 - start > longest.2 {
                        longest = (start, y, x + 1 - start);
                    }
                }
            }
            longest
        };
        let full = longest_run(&progress_frames[2]);
        let half = longest_run(&progress_frames[1]);
        assert!(
            full.2 > if scale == 1.0 { 300 } else { 80 },
            "{layout}: progress must use the available row width"
        );
        assert_eq!(
            half.0, full.0,
            "{layout}: progress must start at the left edge"
        );
        let half_track = progress_frames[1]
            [half.1 * width as usize + half.0..(half.1 + 1) * width as usize]
            .iter()
            .take_while(|p| p.r >= 48 && p.g >= 48 && p.b <= 48)
            .count();
        assert!((half.2 as f32 - half_track as f32 / 2.0).abs() <= 1.5);
        let over_total = longest_run(&progress_frames[3]);
        assert_eq!((over_total.0, over_total.1), (full.0, full.1));
        assert!(
            over_total.2.abs_diff(full.2) <= (2.0 * scale) as usize,
            "Progress must stay bounded when the adjacent byte count changes"
        );
        for frame in [&progress_frames[0], &progress_frames[4]] {
            assert!(
                !frame[full.1 * width as usize + full.0..full.1 * width as usize + full.0 + full.2]
                    .iter()
                    .any(orange),
                "{layout}: zero/unknown totals must not show filled progress"
            );
        }
        store.set_update_status("Downloading update…".into());
        store.set_update_phase(4);
        store.set_update_error("".into());
        store.set_update_total(true);
        store.set_update_progress(0.5);
        let button_x = full.0 as f32 - 40.0; // Button immediately left of the progress bar.
        let button_y = full.1 as f32 + 1.0;
        events.borrow_mut().clear();
        click(&ui, button_x, button_y);
        assert_eq!(*events.borrow(), [("cancel-update".into(), "".into())]);
        events.borrow_mut().clear();
        let row_right = (236.0 + 800.0 * scale).min(width) - 40.0;
        click(&ui, row_right - 6.0, button_y);
        assert!(
            events.borrow().is_empty(),
            "Cancel must replace the left Download button"
        );
        for (phase, expected) in [
            (3, "download-update"),
            (7, "download-update"),
            (5, "install-update"),
        ] {
            store.set_update_phase(phase);
            events.borrow_mut().clear();
            click(&ui, button_x, button_y);
            assert_eq!(
                *events.borrow(),
                [(expected.into(), "".into())],
                "{layout}: phase {phase}"
            );
        }
        store.set_update_phase(6);
        events.borrow_mut().clear();
        click(&ui, button_x, button_y);
        assert!(
            events.borrow().is_empty(),
            "Installation must not start twice"
        );
    }
    ui.hide()?;
    Ok(())
}

#[test]
fn help_center_questions_and_categories() -> Result<()> {
    let (ui, window) = timed_test_window(Rc::new(Cell::default()))?;
    let store = ui.global::<Store>();
    store.set_profiles(Rc::new(slint::VecModel::from(vec!["Default".into()])).into());
    store.set_connected(true);
    let app = RefCell::new(test_support::app(&ui));
    store.on_action(move |action, value| app.borrow_mut().action(&action, &value).unwrap());
    ui.show()?;
    click(&ui, 28.0, 681.0);
    assert_eq!(store.get_page(), 4);
    assert!(!store.get_diagnostics_tab());
    // Compare the area below the first question, excluding its hover and focus effects.
    let below_question = || -> Result<_> {
        slint::platform::update_timers_and_animations();
        let frame = ui.window().take_snapshot()?;
        let width = frame.width() as usize;
        Ok(frame.as_slice()[260 * width..324 * width].to_vec())
    };
    let general = below_question()?;
    // Between the first two question centers, the gap should match the page gutter.
    let frame = ui.window().take_snapshot()?;
    let gap = frame
        .as_slice()
        .chunks_exact(frame.width() as usize)
        .skip(228)
        .take(66)
        .filter(|row| row[600] == row[65])
        .count();
    assert_eq!(gap, 8, "gap between Help questions");
    snapshot(&window, "help.png")?;
    let check_background = || -> Result<()> {
        let frame = ui.window().take_snapshot()?;
        let pixel = |y: usize| frame.as_slice()[y * frame.width() as usize + 1000];
        assert_eq!(pixel(228), pixel(272), "expanded header and answer fill");
        Ok(())
    };
    let mut previous = general.clone();
    for (x, topic) in [
        (130.0, "general"),
        (245.0, "game-bar"),
        (395.0, "recording"),
        (540.0, "other"),
    ] {
        click(&ui, x, 128.0);
        let closed = below_question()?;
        if topic != "general" {
            assert!(closed != previous, "did not switch to {topic}");
        }
        click(&ui, 225.0, 212.0);
        let open = below_question()?;
        assert!(closed != open, "{topic} answer did not expand");
        check_background()?;
        snapshot(&window, &format!("help-{topic}.png"))?;
        key(&ui, Key::Space);
        assert!(closed == below_question()?, "{topic} did not collapse");
        key(&ui, Key::Return);
        assert!(open == below_question()?, "{topic} did not reopen");
        check_background()?;
        if topic == "general" {
            snapshot(&window, "help-keyboard.png")?;
        }
        previous = closed;
    }
    click(&ui, 130.0, 128.0);
    assert!(
        general == below_question()?,
        "stale answer after switching topics"
    );
    click(&ui, 225.0, 212.0);
    ui.window().set_size(slint::LogicalSize::new(960.0, 640.0));
    ui.global::<crate::Theme>().set_text_scale(2.25);
    snapshot(&window, "help-large.png")?;
    ui.hide()?;
    Ok(())
}

#[test]
fn help_diagnostics_copy_tick_replays_and_respects_reduced_motion() -> Result<()> {
    let clock = Rc::new(Cell::default());
    let (ui, window) = timed_test_window(clock.clone())?;
    let store = ui.global::<Store>();
    store.on_copy_frame(copy_tick::frame);
    let theme = ui.global::<crate::Theme>();
    theme.set_animations(true);
    store.set_page(4);
    store.set_diagnostics_tab(true);
    store.set_diagnostics_open(true);
    store.set_diagnostic_text("Local report".into());
    ui.show()?;
    let icon = |ms| -> Result<_> {
        clock.set(Duration::from_millis(ms));
        slint::platform::update_timers_and_animations();
        let image = ui.window().take_snapshot()?;
        Ok(image
            .as_slice()
            .chunks_exact(1280)
            .skip(148)
            .take(32)
            .flat_map(|row| row[84..108].iter().copied())
            .collect::<Vec<_>>())
    };
    let idle = icon(0)?;
    store.set_diagnostic_copies(1);
    icon(1)?;
    let turning = icon(121)?;
    let tick = icon(401)?;
    snapshot(&window, "help-copied.png")?;
    assert!(idle != turning && turning != tick && idle != tick);
    assert!(tick == icon(1001)?);
    store.set_diagnostic_copies(2);
    icon(1002)?;
    assert!(turning == icon(1122)?);
    assert!(idle == icon(3000)?);
    theme.set_animations(false);
    store.set_diagnostic_copies(3);
    icon(3001)?;
    assert!(tick == icon(3010)?);
    assert!(idle == icon(4900)?);
    store.set_diagnostic_copies(4);
    assert!(tick == icon(5000)?);
    // A failed retry must clear the previous success immediately.
    store.set_diagnostic_copies(0);
    assert!(idle == icon(5010)?);
    ui.hide()?;
    Ok(())
}

#[test]
fn help_diagnostics_fill_the_panel_and_scroll_to_the_end() -> Result<()> {
    let (ui, window) = timed_test_window(Rc::new(Cell::default()))?;
    let store = ui.global::<Store>();
    store.set_page(4);
    store.set_diagnostics_tab(true);
    store.set_diagnostics_open(true);
    ui.show()?;
    let pixels = || -> Result<_> {
        slint::platform::update_timers_and_animations();
        let image = ui.window().take_snapshot()?;
        Ok(image
            .as_slice()
            .chunks_exact(1280)
            .skip(610)
            .take(160)
            .flat_map(|row| row[100..280].iter().copied())
            .collect::<Vec<_>>())
    };
    let empty = pixels()?;
    store.set_diagnostic_text(format!("{}First ending", "Display information\n".repeat(80)).into());
    let filled = pixels()?;
    assert!(
        filled != empty,
        "report clipped above the bottom of the panel"
    );
    snapshot(&window, "help-long-report.png")?;
    ui.window().dispatch_event(WindowEvent::PointerScrolled {
        position: slint::LogicalPosition::new(200., 400.),
        delta_x: 0.,
        delta_y: -5000.,
    });
    let end = pixels()?;
    store.set_diagnostic_text(format!("{}Last line", "Display information\n".repeat(80)).into());
    assert!(pixels()? != end, "last line unreachable");
    ui.hide()?;
    Ok(())
}

#[test]
fn help_diagnostics_are_closed_by_default_and_cleared_on_navigation() -> Result<()> {
    let (ui, window) = timed_test_window(Rc::new(Cell::default()))?;
    let store = ui.global::<Store>();
    let weak = ui.as_weak();
    store.on_view_diagnostics(move || {
        let ui = weak.upgrade().unwrap();
        ui.global::<Store>().set_diagnostics_open(true);
    });
    let weak = ui.as_weak();
    store.on_copy_diagnostics(move || {
        let ui = weak.upgrade().unwrap();
        ui.global::<Store>()
            .set_diagnostic_feedback("Copied".into());
    });
    let assert_clear = || {
        slint::platform::update_timers_and_animations();
        assert!(!store.get_diagnostics_open());
        assert!(store.get_diagnostic_text().is_empty());
        assert!(store.get_diagnostic_feedback().is_empty());
    };
    store.set_page(4);
    ui.show()?;
    for exit in ["close", "help", "navigate"] {
        click(&ui, 245.0, 72.0);
        assert_clear();
        assert!(store.get_diagnostics_tab());
        snapshot(&window, "help-diagnostics.png")?;
        click(&ui, 145.0, 164.0);
        assert!(store.get_diagnostics_open());
        click(&ui, 145.0, 164.0);
        assert!(
            store.get_diagnostic_feedback().is_empty(),
            "copy enabled before report arrived"
        );
        store.set_diagnostic_text(
            "Local snapshot\nOverlay: Desktop, visible\nTarget display: 1920x1080".into(),
        );
        click(&ui, 145.0, 164.0);
        assert_eq!(store.get_diagnostic_feedback(), "Copied");
        snapshot(&window, "help-report.png")?;
        match exit {
            "close" => click(&ui, 1235.0, 164.0),
            "help" => click(&ui, 125.0, 72.0),
            _ => store.set_page(3),
        }
        assert_clear();
        assert_eq!(store.get_diagnostics_tab(), exit == "close");
    }
    store.set_page(4);
    store.set_diagnostics_available(false);
    click(&ui, 245.0, 72.0);
    click(&ui, 145.0, 164.0);
    assert_clear();
    snapshot(&window, "help-web.png")?;
    ui.hide()?;
    Ok(())
}
