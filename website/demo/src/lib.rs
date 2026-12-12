use slint::{ComponentHandle, Model};
use wasm_bindgen::prelude::*;

slint::include_modules!();

#[path = "../../../apps/editor/src/features/mod.rs"]
mod features;
mod platform;

// These modules are shared with Windows, including branches that require
// native services. The preview supplies its own in-memory host below.
#[allow(dead_code)]
mod editor {
    include!(concat!(env!("OUT_DIR"), "/editor.rs"));
}
#[allow(dead_code)]
mod app {
    include!(concat!(env!("OUT_DIR"), "/engine_app.rs"));
}
mod commands {
    include!(concat!(env!("OUT_DIR"), "/engine_commands.rs"));
}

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
        let editor = editor::connect(&ui).map_err(|error| JsError::new(&error.to_string()))?;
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
