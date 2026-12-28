use anyhow::Result;
use crosshair_core::{AppState, Id, protocol::EngineStatus};
use ksni::{
    MenuItem,
    blocking::{Handle, TrayMethods},
    menu::{StandardItem, SubMenu},
};
use std::cell::Cell;

use super::Action;

struct Tray {
    notify: Box<dyn Fn(Action) + Send>,
    presets: Vec<(Id, String)>,
    selected: Option<Id>,
    visible: bool,
    enabled: bool,
    error: Option<String>,
}

impl Tray {
    fn item(&self, label: &str, action: Action) -> MenuItem<Self> {
        StandardItem {
            label: label.into(),
            enabled: self.enabled,
            activate: Box::new(move |tray: &mut Self| (tray.notify)(action)),
            ..Default::default()
        }
        .into()
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "crosshair-rs".into()
    }
    fn title(&self) -> String {
        "Crosshair-RS".into()
    }
    fn icon_theme_path(&self) -> String {
        std::env::var_os("APPDIR")
            .map(|dir| {
                std::path::Path::new(&dir)
                    .join("usr/share/icons")
                    .to_string_lossy()
                    .into_owned()
            })
            .unwrap_or_default()
    }
    fn icon_name(&self) -> String {
        "crosshair-rs".into()
    }
    fn activate(&mut self, _: i32, _: i32) {
        (self.notify)(Action::Open)
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items = vec![
            self.item("Open Crosshair-RS", Action::Open),
            self.item(
                if self.visible {
                    "Hide crosshair"
                } else {
                    "Show crosshair"
                },
                Action::Toggle,
            ),
            SubMenu {
                label: "Presets".into(),
                submenu: self
                    .presets
                    .iter()
                    .map(|(id, name)| {
                        let label = if self.selected == Some(*id) {
                            format!("✓ {name}")
                        } else {
                            name.clone()
                        };
                        self.item(&label, Action::Preset(*id))
                    })
                    .collect(),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
        ];
        if let Some(error) = &self.error {
            items.push(
                StandardItem {
                    label: error.clone(),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
            items.push(self.item("Retry save and quit", Action::RetryQuit));
            items.push(self.item("Discard unsaved changes and quit", Action::DiscardQuit));
        } else {
            items.push(self.item("Quit", Action::Quit));
        }
        items
    }
}

#[derive(PartialEq, Clone, Copy)]
struct Snapshot {
    revision: u64,
    selected: Option<Id>,
    visible: bool,
    enabled: bool,
    save_failed: bool,
}

impl Snapshot {
    fn new(state: &AppState, status: &EngineStatus, enabled: bool) -> Self {
        Self {
            revision: state.revision,
            selected: status.selected_preset,
            visible: status.enabled,
            enabled,
            save_failed: status.save_error.is_some(),
        }
    }
}

#[test]
fn successful_retry_refreshes_the_tray_without_an_edit() {
    let state = AppState::default();
    let mut status = EngineStatus {
        save_error: Some("Disk full".into()),
        ..Default::default()
    };
    let failed = Snapshot::new(&state, &status, true);
    status.save_error = None;
    assert!(failed != Snapshot::new(&state, &status, true));
}

pub struct Worker {
    handle: Option<Handle<Tray>>,
    last: Cell<Option<Snapshot>>,
}

impl Worker {
    pub fn start(notify: impl Fn(Action) + Send + 'static) -> Result<Self> {
        let tray = Tray {
            notify: Box::new(notify),
            presets: Vec::new(),
            selected: None,
            visible: false,
            enabled: true,
            error: None,
        };
        // A missing StatusNotifier host must not prevent the editor from opening.
        Ok(Self {
            handle: tray.assume_sni_available(true).spawn().ok(),
            last: Cell::new(None),
        })
    }
    pub fn update(&self, state: &AppState, status: &EngineStatus, enabled: bool) {
        let Some(handle) = &self.handle else {
            return;
        };
        let snapshot = Snapshot::new(state, status, enabled);
        let previous = self.last.replace(Some(snapshot));
        if previous == Some(snapshot) {
            return;
        }
        handle.update(|tray| {
            if previous.is_none_or(|p| p.revision != state.revision) {
                tray.presets = state
                    .presets
                    .iter()
                    .map(|p| (p.id, p.name.clone()))
                    .collect();
            }
            tray.visible = snapshot.visible;
            tray.selected = snapshot.selected;
            tray.enabled = enabled;
            if !snapshot.save_failed {
                tray.error = None;
            }
        });
    }
    pub fn save_error(&self, error: &str) {
        if let Some(handle) = &self.handle {
            handle.update(|tray| {
                tray.enabled = true;
                tray.error = Some(error.into());
            });
        }
    }
}
