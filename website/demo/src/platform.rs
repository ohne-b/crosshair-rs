//! Browser equivalents of the services the Windows editor expects.
use anyhow::{Result, bail};
use crosshair_core::{AppState, Id};
use wasm_bindgen::prelude::*;

pub mod client;
#[allow(dead_code)]
pub mod preview {
    include!(concat!(env!("OUT_DIR"), "/preview.rs"));
}

#[wasm_bindgen(js_namespace = editorHost)]
extern "C" {
    fn open_url(url: &str);
    fn maximize();
}

fn desktop_only<T>() -> Result<T> {
    bail!("This action needs the Windows app.")
}

pub mod storage {
    use super::*;
    use std::collections::BTreeSet;

    pub struct Store;
    impl Store {
        pub fn load(&self) -> Result<AppState> {
            let mut state = AppState::default();
            let blue = crosshair_core::browse::presets()
                .into_iter()
                .find(|preset| preset.name == "Blue outline")
                .expect("built-in Blue outline preset");
            let saved = blue.duplicate(blue.name.clone());
            state.active_profile_mut().unwrap().selected_preset = saved.id;
            state.presets.push(saved);
            Ok(state)
        }
    }

    pub fn prune_asset_index(_: &mut AppState, _: &BTreeSet<Id>) -> bool {
        false
    }
}

// The browser has one in-process client and no operating-system overlay.
pub mod ipc {
    pub struct Client;
    impl Client {
        pub fn send(&self, _: crosshair_core::protocol::ServerMessage) {}
    }
}

pub mod overlay {
    pub mod render {
        pub struct Key;
        impl Key {
            pub fn new(_: &crosshair_core::Preset, _: f32) -> Self {
                Self
            }
        }
    }
}

pub mod accessibility {
    pub struct Appearance {
        pub text_scale: f32,
        pub animations: bool,
        pub colors: Option<[u32; 4]>,
    }
}

pub mod frame {
    use super::*;

    pub struct Handle;
    pub fn handle(_: &slint::Window) -> Result<Handle> {
        Ok(Handle)
    }
    pub fn pointer_position(_: Handle) -> Result<[f32; 2]> {
        desktop_only()
    }
    pub fn caption_action(_: Handle, action: &str) -> Result<()> {
        if action == "window-maximize" {
            maximize();
            Ok(())
        } else {
            desktop_only()
        }
    }
    pub fn focus(_: Handle) {}
    pub fn set_theme(ui: &crate::AppWindow, choice: crosshair_core::AppTheme) {
        use slint::ComponentHandle;
        ui.global::<crate::Theme>().set_selected(choice as i32);
    }
    pub fn apply_colors(_: &crate::AppWindow) {}
}

pub mod dialogs {
    use super::{desktop_only, frame::Handle};
    use anyhow::Result;
    use std::{
        cell::RefCell,
        path::{Path, PathBuf},
    };

    pub enum FileKind {
        Document,
        Image,
        Png,
        Svg,
        Executable,
    }
    impl FileKind {
        pub fn accepts(&self, _: &Path) -> bool {
            false
        }
    }
    pub fn choose(_: Handle, _: bool, _: FileKind, _: &str) -> Result<Option<PathBuf>> {
        desktop_only()
    }
    pub fn open_url(_: Handle, url: &str) -> Result<()> {
        super::open_url(url);
        Ok(())
    }

    // Layer copy/paste stays inside this editor instance.
    thread_local! { static LAYERS: RefCell<String> = const { RefCell::new(String::new()) }; }
    pub fn copy(_: Handle, text: &str) -> Result<()> {
        LAYERS.with(|layers| *layers.borrow_mut() = text.into());
        Ok(())
    }
    pub fn paste(_: Handle) -> Result<String> {
        Ok(LAYERS.with(|layers| layers.borrow().clone()))
    }
    pub fn clipboard_sequence() -> u32 {
        0
    }
    pub fn copy_if_current(_: Handle, _: &str, _: Option<u32>) -> Result<()> {
        desktop_only()
    }
    pub fn paste_limited(_: Handle, _: usize) -> Result<String> {
        desktop_only()
    }
}
