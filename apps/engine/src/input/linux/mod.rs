mod wayland;
mod x11;

use anyhow::{Result, ensure};
use crosshair_core::{AppState, Id, InputEvent, InputKey};
use std::sync::Arc;

type Notify = Arc<dyn Fn(Change) + Send + Sync>;

pub enum Change {
    Edge(InputEvent),
    Removed(u64),
    AlreadyHeld(InputEvent),
    Connected,
    Error(String),
}

pub enum Registration {
    X11(x11::Reader),
    Wayland(wayland::Reader),
}

pub use wayland::run_helper;

impl Registration {
    pub fn start(notify: impl Fn(u64, Change) + Send + Sync + 'static) -> Result<Self> {
        if crosshair_platform::desktop::is_wayland() {
            Ok(Self::Wayland(wayland::Reader::new(Arc::new(notify))))
        } else {
            Ok(Self::X11(x11::Reader::new(Arc::new(move |change| {
                notify(0, change)
            }))?))
        }
    }

    // Disabling or replacing a reader invalidates packets already in the owner queue.
    pub fn accepts(&mut self, generation: u64, change: &Change) -> bool {
        match self {
            Self::X11(_) => generation == 0,
            Self::Wayland(reader) => reader.accepts(generation, change),
        }
    }

    pub fn enable(&mut self, enabled: bool) -> Result<()> {
        let Self::Wayland(reader) = self else {
            anyhow::bail!("X11 already supplies native input")
        };
        reader.enable(enabled)
    }

    pub fn update(
        &mut self,
        mouse: bool,
        state: &AppState,
        profile: Id,
        capturing: bool,
    ) -> Result<()> {
        match self {
            Self::X11(reader) => reader.update(mouse),
            Self::Wayland(reader) => reader.update(state, profile, mouse, capturing),
        }
    }
}

use crosshair_core::input::linux_keyboard as keyboard;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn physical_keys_preserve_modifiers_and_keypad_positions() {
        assert_eq!(
            keyboard(17),
            Some(InputKey::Keyboard {
                scan_code: 0x11,
                extended: false
            })
        );
        assert_ne!(keyboard(97), keyboard(29));
        assert_ne!(keyboard(96), keyboard(28));
        assert_eq!(keyboard(119), Some(InputKey::Pause));
        assert_eq!(keyboard(0), None);
    }
}
