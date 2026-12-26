//! Deliver the desktop protocol in memory instead of connecting to a named pipe.
use super::{desktop_only, storage::Store};
use crate::app::App;
use anyhow::Result;
use crosshair_core::{AppState, Asset, Id, Preset, protocol::*};
use crosshair_renderer::AssetData;
use std::{cell::RefCell, collections::BTreeSet, path::PathBuf, rc::Rc, sync::Arc};

pub struct Options;

#[allow(dead_code)]
pub enum Event {
    Reused,
    Connected,
    State(AppState),
    Message(ServerMessage),
    Completed {
        tag: String,
        revision: u64,
        reply: Reply,
    },
    Failed {
        tag: String,
        message: String,
        conflict: bool,
    },
    Disconnected(String),
    Activity(Option<&'static str>),
}

type Events = Arc<dyn Fn(u64, Event) + Send + Sync>;

#[derive(Clone)]
pub struct Client {
    engine: Rc<RefCell<App>>,
    events: Events,
}

impl Client {
    pub fn start(_: Options, events: Events) -> Self {
        let engine = App::open(&Store, false).expect("initialize sample presets");
        events(1, Event::Connected);
        Self {
            engine: Rc::new(RefCell::new(engine)),
            events,
        }
    }

    pub fn showcase(&self, _: Vec<u8>) -> Result<()> {
        desktop_only()
    }

    pub fn accepts(&self, epoch: u64) -> bool {
        epoch == 1
    }

    pub fn command(&self, tag: &str, command: Command) -> Result<()> {
        let mut engine = self.engine.borrow_mut();
        let result = match command {
            Command::Flush | Command::ClearPreview | Command::PreviewPreset { .. } => {
                Ok(Reply::Ack {
                    document_revision: None,
                })
            }
            Command::ReadStartup => Ok(Reply::Status {
                status: engine.status(),
            }),
            Command::BeginCapture { .. }
            | Command::SetStartup { .. }
            | Command::InstallUpdate
            | Command::Uninstall
            | Command::CheckUpdate
            | Command::OpenDataDirectory
            | Command::OpenGameBar => desktop_only(),
            _ => engine.command(Id::nil(), command),
        };
        let event = match result {
            Ok(reply) => Event::Completed {
                tag: tag.into(),
                revision: engine.state.revision,
                reply,
            },
            Err(error) => Event::Failed {
                tag: tag.into(),
                message: error.to_string(),
                conflict: false,
            },
        };
        (self.events)(1, event);
        if !matches!(tag, "preview" | "clear-preview" | "save-flush") {
            self.status(&mut engine);
        }
        Ok(())
    }

    fn status(&self, engine: &mut App) {
        engine.status.revision += 1;
        (self.events)(
            1,
            Event::Message(ServerMessage::Changed {
                revision: engine.state.revision,
                status: engine.status(),
                document: None,
                structure: false,
            }),
        );
    }

    pub fn refresh(&self) {
        let mut engine = self.engine.borrow_mut();
        (self.events)(1, Event::State(engine.state.clone()));
        self.status(&mut engine);
    }

    pub fn document(&self, tag: &str, preset: Preset, expected_revision: u64) -> Result<()> {
        self.command(
            tag,
            Command::ReplacePreset {
                preset,
                expected_revision,
            },
        )
    }

    pub fn preview(&self, preset: Preset) -> Result<()> {
        self.command(
            "preview",
            Command::PreviewPreset {
                expected_revision: preset.revision,
                preset,
            },
        )
    }

    pub fn state(&self) -> Result<AppState> {
        Ok(self.engine.borrow().state.clone())
    }
    pub fn stop(&self) {}
    pub fn pin_assets(&self, _: BTreeSet<Id>) {}
    pub fn cached_asset(&self, _: Id) -> Option<AssetData> {
        None
    }
    pub fn asset(&self, _: Id, _: Asset) -> Result<AssetData> {
        desktop_only()
    }
    pub fn restage_asset(&self, _: AssetData) -> Result<Id> {
        desktop_only()
    }
    pub fn reconnect(&self) -> Result<()> {
        desktop_only()
    }
    pub fn stage_file(&self, _: PathBuf, _: StagingPurpose, _: &str) -> Result<()> {
        desktop_only()
    }
    pub fn export_draft(&self, _: Preset, _: PathBuf, _: DraftFormat) -> Result<()> {
        desktop_only()
    }
}
