use std::{collections::HashMap, sync::Arc};

use wayland_client::{Connection, Dispatch, QueueHandle, event_created_child, globals::GlobalList};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1::{self as handle, ZwlrForeignToplevelHandleV1 as Handle},
    zwlr_foreign_toplevel_manager_v1::{self as manager, ZwlrForeignToplevelManagerV1 as Manager},
};

use super::{
    super::{Event, Inbox, Notify, Pending, app_id, kwin},
    Desktop,
};

#[derive(Default)]
pub(super) struct Focus {
    watching: bool,
    manager: Option<Manager>,
    windows: HashMap<Handle, Window>,
    current: Option<Handle>,
    changed: bool,
    kwin: Option<zbus::blocking::Connection>,
}

#[derive(Default)]
struct Window {
    id: Option<String>,
    active: bool,
}

impl Focus {
    pub fn update(
        &mut self,
        pending: &Pending,
        globals: &GlobalList,
        qh: &QueueHandle<Desktop>,
        inbox: &Arc<Inbox>,
        notify: &Notify,
    ) {
        if let Some(enabled) = pending.watch_focus.filter(|value| *value != self.watching) {
            self.watching = enabled;
            self.clear();
            notify(Event::Focus(None));
            if !enabled {
                return;
            }
            if let Ok(manager) = globals.bind(qh, 1..=3, ()) {
                self.manager = Some(manager);
            } else {
                self.kwin = kwin::listen(inbox.clone()).ok();
                notify(Event::FocusUnavailable);
            }
        }
        if self.kwin.is_some()
            && let Some(id) = &pending.kwin_focus
        {
            notify(Event::Focus(id.clone()));
        }
        if self.changed {
            self.changed = false;
            // A finished manager can no longer tell us when focus returns.
            if self.manager.is_none() {
                notify(Event::FocusUnavailable);
                return;
            }
            let id = self
                .current
                .as_ref()
                .and_then(|h| self.windows.get(h))
                .and_then(|w| w.id.clone());
            notify(Event::Focus(id));
        }
    }

    fn clear(&mut self) {
        if let Some(manager) = self.manager.take() {
            manager.stop();
        }
        self.kwin = None;
        self.current = None;
        self.changed = false;
        for (window, _) in self.windows.drain() {
            window.destroy();
        }
    }
}

impl Dispatch<Manager, ()> for Desktop {
    fn event(
        desktop: &mut Self,
        manager: &Manager,
        event: manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let focus = &mut desktop.focus;
        let watching = focus.manager.as_ref() == Some(manager);
        match event {
            manager::Event::Toplevel { toplevel } if watching => {
                focus.windows.insert(toplevel, Window::default());
            }
            manager::Event::Toplevel { toplevel } => toplevel.destroy(),
            manager::Event::Finished if watching => {
                focus.manager = None;
                focus.clear();
                focus.changed = true;
            }
            _ => {}
        }
    }

    event_created_child!(Desktop, Manager, [manager::EVT_TOPLEVEL_OPCODE => (Handle, ())]);
}

impl Dispatch<Handle, ()> for Desktop {
    fn event(
        desktop: &mut Self,
        handle: &Handle,
        event: handle::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let focus = &mut desktop.focus;
        let Some(window) = focus.windows.get_mut(handle) else {
            return;
        };
        match event {
            handle::Event::AppId { app_id: value } => window.id = app_id(&value),
            handle::Event::State { state } => {
                window.active = state
                    .chunks_exact(4)
                    .any(|s| s == (handle::State::Activated as u32).to_ne_bytes());
            }
            handle::Event::Done if window.active => {
                focus.current = Some(handle.clone());
                focus.changed = true;
            }
            handle::Event::Done if focus.current.as_ref() == Some(handle) => {
                focus.current = None;
                focus.changed = true;
            }
            handle::Event::Closed => {
                if focus.current.as_ref() == Some(handle) {
                    focus.current = None;
                    focus.changed = true;
                }
                focus.windows.remove(handle);
                handle.destroy();
            }
            _ => {}
        }
    }
}
