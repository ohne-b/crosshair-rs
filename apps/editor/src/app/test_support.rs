use super::*;
use slint::platform::{Platform, WindowAdapter, WindowEvent, software_renderer::*};

pub(super) fn test_window() -> AppWindow {
    struct Headless;
    impl Platform for Headless {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
            Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
        }
    }
    slint::platform::set_platform(Box::new(Headless)).unwrap();
    let ui = AppWindow::new().unwrap();
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    ui
}

pub(super) fn app(ui: &AppWindow) -> App {
    App::new(
        ui,
        Client::disconnected_for_test(),
        preview::Preview::idle_for_test(),
    )
}

pub(super) fn pointer(ui: &AppWindow, kind: i32, x: f32, y: f32) {
    let position = slint::LogicalPosition::new(x, y);
    let button = slint::platform::PointerEventButton::Left;
    ui.window().dispatch_event(match kind {
        0 => WindowEvent::PointerPressed { position, button },
        1 => WindowEvent::PointerMoved { position },
        2 => WindowEvent::PointerReleased { position, button },
        _ => unreachable!(),
    });
}

pub(super) fn click(ui: &AppWindow, x: f32, y: f32) {
    pointer(ui, 0, x, y);
    pointer(ui, 2, x, y);
}

pub(super) fn key(ui: &AppWindow, text: impl Into<SharedString>) {
    let text = text.into();
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text });
}

pub(super) fn test_pick_map(preset: &Preset) -> Result<crosshair_renderer::CanvasHitMap> {
    let visible = LayerBounds {
        left: -64.0,
        top: -64.0,
        right: 64.0,
        bottom: 64.0,
    };
    Ok(crosshair_renderer::Renderer::new()?
        .render_canvas_frame(
            preset,
            CanvasView {
                visible,
                scale: 8.0,
            },
            &|_| anyhow::bail!("Unexpected image"),
            true,
            || false,
        )?
        .hits)
}
