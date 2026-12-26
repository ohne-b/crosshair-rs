use slint::{ComponentHandle, Model};
use wasm_bindgen::prelude::*;

slint::include_modules!();

#[path = "../../../apps/editor/src/features/mod.rs"]
mod features;
mod platform;

use web_time::Instant;

#[allow(dead_code)]
#[path = "../../../apps/editor/src"]
mod desktop {
    pub mod app;
}
use desktop::app as editor;
#[allow(dead_code)]
#[path = "../../../apps/engine/src/app.rs"]
mod app;
#[path = "../../../apps/engine/src/commands.rs"]
mod commands;

use platform::{ipc, overlay, storage};

#[wasm_bindgen]
pub struct Preview {
    ui: AppWindow,
    _editor: std::rc::Rc<std::cell::RefCell<editor::App>>,
}

#[wasm_bindgen]
impl Preview {
    #[wasm_bindgen(constructor)]
    pub fn launch() -> Result<Preview, JsValue> {
        let backend = i_slint_backend_winit::Backend::builder()
            .with_spawn_event_loop(true)
            .build()?;
        slint::platform::set_platform(Box::new(backend))
            .map_err(|error| JsError::new(&error.to_string()))?;
        let ui = AppWindow::new()?;
        let store = ui.global::<Store>();
        store.set_diagnostics_available(false);
        store.set_version(option_env!("EDITOR_VERSION").unwrap_or("Web").into());
        store.set_browsing(true);
        let editor = editor::connect_web(&ui);
        ui.show()?;
        slint::run_event_loop()?;
        Ok(Self {
            ui,
            _editor: editor,
        })
    }

    pub fn render_scale(&self, scale_factor: f32) {
        self.ui
            .window()
            .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor });
    }

    pub fn ready(&self) -> bool {
        let store = self.ui.global::<Store>();
        store.get_connected()
            && store.get_presets().row_count() > 0
            && store
                .get_presets()
                .iter()
                .all(|row| row.thumbnail.size().width > 0)
    }

    pub fn page(&self) -> i32 {
        self.ui.global::<Store>().get_page()
    }
}
