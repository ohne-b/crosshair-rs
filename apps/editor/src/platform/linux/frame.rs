use crate::{AppWindow, Theme};
use anyhow::{Context, Result, ensure};
use crosshair_platform::identity::editor_lock;
use slint::{
    ComponentHandle,
    winit_030::{WinitWindowAccessor, winit::event::WindowEvent},
};
use std::{cell::Cell, fs::File, fs::TryLockError, process::Command};

pub type Owner = AppWindow;

pub fn owner(ui: AppWindow) -> Result<Owner> {
    Ok(ui)
}

pub fn window_attributes(
    attributes: slint::winit_030::winit::window::WindowAttributes,
) -> slint::winit_030::winit::window::WindowAttributes {
    use slint::winit_030::winit::platform::wayland::WindowAttributesExtWayland;
    attributes.with_name("crosshair-rs", "crosshair-rs")
}

pub struct Instance {
    _lock: File,
}

impl Instance {
    pub fn acquire(scope: &str) -> Result<Option<Self>> {
        let lock = editor_lock(scope)?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(Self { _lock: lock })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }
}

thread_local! {
    static POINTER: Cell<[f32;2]> = const { Cell::new([-1.0;2]) };
}

pub fn observe(window: &slint::Window, event: &WindowEvent) {
    match event {
        WindowEvent::CursorMoved { position, .. } => {
            POINTER.set([position.x as f32, position.y as f32])
        }
        WindowEvent::CursorLeft { .. } | WindowEvent::Focused(false) => {
            POINTER.set([-1.0; 2]);
            super::super::dialogs::invalidate_pending_copy();
        }
        WindowEvent::Resized(_)
        | WindowEvent::ScaleFactorChanged { .. }
        | WindowEvent::Moved(_) => {
            if let Some(Some(monitor)) = window.with_winit_window(|native| native.current_monitor())
            {
                let size = monitor.size().to_logical::<f32>(monitor.scale_factor());
                crate::app::monitor_size_changed([size.width, size.height]);
            }
        }
        _ => {}
    }
}

pub fn pointer_position(_: AppWindow) -> Result<[f32; 2]> {
    Ok(POINTER.get())
}

pub fn caption_action(ui: AppWindow, action: &str) -> Result<()> {
    let window = ui.window();
    match action {
        "window-minimize" => window.set_minimized(true),
        "window-maximize" => window.set_maximized(!window.is_maximized()),
        "window-close" => window.dispatch_event(slint::platform::WindowEvent::CloseRequested),
        _ => anyhow::bail!("Unknown window action"),
    }
    Ok(())
}

pub fn focus(ui: AppWindow) {
    ui.window().set_minimized(false);
    ui.window()
        .with_winit_window(|window| window.focus_window());
}

pub fn set_theme(ui: &AppWindow, choice: crosshair_core::AppTheme) {
    ui.global::<Theme>().set_selected(choice as i32);
}

pub fn install_kwin_script() -> Result<()> {
    let source = std::env::current_exe()?
        .parent()
        .and_then(|dir| dir.parent())
        .and_then(|lib| lib.parent())
        .context("Missing AppImage data directory")?
        .join("share/kwin/scripts/crosshair-rs");
    ensure!(
        source.join("metadata.json").is_file(),
        "The KWin script is missing from this AppImage"
    );
    let status = Command::new("kpackagetool6")
        .args(["--type", "KWin/Script", "--install"])
        .arg(source)
        .status()
        .context("Could not run kpackagetool6. Check that KDE Plasma 6 is installed.")?;
    ensure!(
        status.success(),
        "KWin could not install the script. Check whether Crosshair-RS is already listed in KWin Scripts."
    );
    Ok(())
}

pub fn shortcut_event(event: &WindowEvent) -> Option<(crosshair_core::InputKey, bool)> {
    use crosshair_core::{InputKey, input::linux_keyboard};
    use slint::winit_030::winit::{
        event::{MouseButton, MouseScrollDelta},
        platform::scancode::PhysicalKeyExtScancode,
    };
    match event {
        WindowEvent::KeyboardInput {
            event,
            is_synthetic: false,
            ..
        } if !event.repeat => {
            let code = u16::try_from(event.physical_key.to_scancode()?).ok()?;
            Some((linux_keyboard(code)?, event.state.is_pressed()))
        }
        WindowEvent::MouseInput { state, button, .. } => {
            let button = match button {
                MouseButton::Left => 1,
                MouseButton::Right => 2,
                MouseButton::Middle => 3,
                MouseButton::Back => 4,
                MouseButton::Forward => 5,
                MouseButton::Other(_) => return None,
            };
            Some((InputKey::Mouse { button }, state.is_pressed()))
        }
        WindowEvent::MouseWheel { delta, .. } => {
            let y = match delta {
                MouseScrollDelta::LineDelta(_, y) => f64::from(*y),
                MouseScrollDelta::PixelDelta(position) => position.y,
            };
            (y != 0.0).then_some((InputKey::Wheel { up: y > 0.0 }, true))
        }
        _ => None,
    }
}
