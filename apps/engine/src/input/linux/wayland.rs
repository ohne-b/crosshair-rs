//! Only explicitly enabled gameplay bindings leave the separate input reader.
//! Shortcut capture uses the focused editor and never expands device access.

mod helper;
pub use helper::run_helper;

use super::*;
use anyhow::Context;
use std::{
    fs::File,
    io::{Read, Write},
    os::{fd::OwnedFd, unix::fs::MetadataExt},
    path::Path,
    process::{Command, Stdio},
};

const MASK_BYTES: usize = 40;
const WHEEL: usize = MASK_BYTES - 1;
type Mask = [u8; MASK_BYTES];

fn binding(code: u16) -> Option<InputKey> {
    match code {
        272..=276 => Some(InputKey::Mouse {
            button: (code - 271) as u8,
        }),
        _ => keyboard(code),
    }
}

fn selected(mask: &Mask, code: u16) -> bool {
    let code = usize::from(code);
    code / 8 < WHEEL && mask[code / 8] & (1 << (code % 8)) != 0
}

fn valid_mask(mask: &Mask) -> bool {
    mask[WHEEL] <= 1
        && (0..(WHEEL * 8) as u16).all(|code| !selected(mask, code) || binding(code).is_some())
}

fn mask(state: &AppState, profile: Id, mouse: bool) -> Mask {
    let mut keys = std::collections::BTreeSet::new();
    if let Some(chord) = &state.settings.global_toggle {
        keys.insert(chord.trigger);
    }
    if let Some(profile) = state.profile(profile) {
        keys.extend(profile.actions.chords().map(|c| c.trigger));
        keys.extend(
            profile
                .bindings
                .iter()
                .filter(|b| b.enabled)
                .filter_map(|b| b.chord.as_ref().map(|c| c.trigger)),
        );
    }
    let mut mask = [0; MASK_BYTES];
    for code in 1..=276 {
        let Some(key) = binding(code) else { continue };
        if (!matches!(key, InputKey::Mouse { .. }) || mouse)
            && (keys.contains(&key)
                || (!keys.is_empty() && crosshair_core::input::modifier_bit(key).is_some()))
        {
            mask[code as usize / 8] |= 1 << (code % 8);
        }
    }
    mask[WHEEL] = u8::from(mouse && keys.iter().any(|k| matches!(k, InputKey::Wheel { .. })));
    mask
}

// AppImages are normally writable by their owner. Only a system installation
// may supply the executable and adjacent libraries loaded by pkexec.
fn system_reader(program: &Path) -> bool {
    program.is_absolute()
        && program.is_file()
        && program.ancestors().all(|p| {
            std::fs::symlink_metadata(p)
                .is_ok_and(|m| !m.is_symlink() && m.uid() == 0 && m.mode() & 0o022 == 0)
        })
        && program
            .with_file_name("libSDL3.so.0")
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.uid() == 0 && m.mode() & 0o022 == 0)
}

pub(crate) struct Reader {
    notify: Arc<dyn Fn(u64, Change) + Send + Sync>,
    epoch: u64,
    stream: Option<File>,
    mask: Option<Mask>,
    configuration: Option<(u64, Id, bool, bool)>,
    pending: usize,
}

impl Reader {
    pub(super) fn new(notify: Arc<dyn Fn(u64, Change) + Send + Sync>) -> Self {
        Self {
            notify,
            epoch: 0,
            stream: None,
            mask: None,
            configuration: None,
            pending: 0,
        }
    }

    pub(super) fn accepts(&mut self, epoch: u64, change: &Change) -> bool {
        if self.stream.is_none() || self.epoch != epoch {
            return false;
        }
        // Each replacement mask ends with a Connected packet. Suppress edges
        // until the last acknowledgement, including a shortcut also received
        // by the focused editor. Device resets and held keys still reconcile.
        if matches!(change, Change::Connected) {
            self.pending = self.pending.saturating_sub(1);
        }
        self.pending == 0 || !matches!(change, Change::Edge(_))
    }

    pub(super) fn enable(&mut self, enabled: bool) -> Result<()> {
        ensure!(
            !enabled || self.stream.is_none(),
            "Game controls are already active or awaiting permission"
        );
        self.epoch = self.epoch.wrapping_add(1);
        let epoch = self.epoch;
        self.stream = None;
        self.mask = None;
        self.configuration = None;
        self.pending = 0;
        if !enabled {
            return Ok(());
        }
        let program = [
            "/usr/lib/crosshair-rs/crosshair-engine",
            "/usr/local/lib/crosshair-rs/crosshair-engine",
        ]
        .into_iter()
        .find(|path| system_reader(Path::new(path)))
        .context("Install the system input component to enable Wayland game controls")?;
        let session = std::env::var("XDG_SESSION_ID").unwrap_or_default();
        let mut child = Command::new("/usr/bin/pkexec")
            .args([
                "--disable-internal-agent",
                program,
                "--game-input",
                &session,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .context("Could not request permission for game controls")?;
        let control = child.stdin.take().context("Missing game control pipe")?;
        // Never block the engine while a permission dialog is open. Each
        // subscription fits in PIPE_BUF, so nonblocking writes are atomic.
        rustix::fs::fcntl_setfl(&control, rustix::fs::OFlags::NONBLOCK)?;
        let mut output = child.stdout.take().context("Missing game input channel")?;
        let notify = self.notify.clone();
        let notify = move |change| notify(epoch, change);
        std::thread::Builder::new()
            .name("game controls".into())
            .spawn(move || {
                let mut packet = [0u8; 4];
                while output.read_exact(&mut packet).is_ok() {
                    let [device, lo, hi, value] = packet;
                    let code = u16::from_le_bytes([lo, hi]);
                    let key = match code {
                        0 => {
                            notify(Change::Connected);
                            continue;
                        }
                        1_000 => {
                            notify(Change::Removed(device.into()));
                            continue;
                        }
                        1_001 => InputKey::Wheel { up: value != 0 },
                        _ => {
                            let Some(key) = binding(code) else {
                                continue;
                            };
                            key
                        }
                    };
                    let event = InputEvent {
                        device: device.into(),
                        key,
                        down: value != 0 || code == 1_001,
                    };
                    notify(if value == 2 {
                        Change::AlreadyHeld(event)
                    } else {
                        Change::Edge(event)
                    });
                }
                drop(output);
                let result = child.wait();
                let message = match result.ok().and_then(|s| s.code()) {
                    Some(126 | 127) => "Game controls permission was cancelled or unavailable",
                    Some(0) => "Game controls disconnected. Enable them again after unlocking.",
                    _ => "Game controls unavailable. Check your local session and input devices.",
                };
                notify(Change::Error(message.into()));
            })?;
        self.stream = Some(File::from(OwnedFd::from(control)));
        Ok(())
    }

    pub(super) fn update(
        &mut self,
        state: &AppState,
        profile: Id,
        mouse: bool,
        capturing: bool,
    ) -> Result<()> {
        if let Some(stream) = &mut self.stream {
            let configuration = (state.revision, profile, mouse, capturing);
            if self.configuration == Some(configuration) {
                return Ok(());
            }
            self.configuration = Some(configuration);
            let next = if capturing {
                [0; MASK_BYTES]
            } else {
                mask(state, profile, mouse)
            };
            if self.mask != Some(next) {
                if let Err(error) = stream.write_all(&next) {
                    self.stream = None;
                    return Err(error.into());
                }
                self.mask = Some(next);
                self.pending += 1;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capture_drops_queued_edges_until_the_reader_has_rearmed() {
        let mut reader = Reader::new(Arc::new(|_, _| {}));
        let (_rx, tx) = std::io::pipe().unwrap();
        reader.stream = Some(File::from(OwnedFd::from(tx)));
        let state = AppState::default();
        let profile = state.active_profile;
        reader.update(&state, profile, false, false).unwrap();
        assert!(reader.accepts(0, &Change::Connected));
        reader.update(&state, profile, false, true).unwrap();
        reader.update(&state, profile, false, false).unwrap();
        let edge = Change::Edge(InputEvent {
            device: 1,
            key: binding(44).unwrap(),
            down: true,
        });
        assert!(!reader.accepts(0, &edge));
        assert!(reader.accepts(0, &Change::Connected));
        assert!(!reader.accepts(0, &edge));
        assert!(reader.accepts(0, &Change::Connected));
        assert!(reader.accepts(0, &edge));
        reader.enable(false).unwrap();
        assert!(!reader.accepts(0, &edge));
    }

    #[test]
    fn large_profiles_are_allowed_but_unknown_controls_are_not() {
        let mut keys = [0; MASK_BYTES];
        for code in 1..=83 {
            keys[code / 8] |= 1 << (code % 8);
        }
        assert!(valid_mask(&keys));
        keys[0] |= 1;
        assert!(!valid_mask(&keys));
    }

    #[test]
    fn permission_only_covers_configured_controls() {
        let state = AppState::default();
        let profile = state.active_profile;
        let selected_keys = mask(&state, profile, false);
        assert!(selected(&selected_keys, 44));
        assert!(!selected(&selected_keys, 16));
        assert!(!selected(&selected_keys, 272));
        assert_eq!(selected_keys[WHEEL], 0);
        assert!(!selected(&selected_keys, u16::MAX));
    }
}
