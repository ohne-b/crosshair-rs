//! Bounded wire contracts; transport authentication belongs to the native hosts.
use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    Binding, GamepadControl, Id, InputChord, InputSource, PROTOCOL_VERSION, Preset, Profile,
    Settings,
};

pub const MAX_FRAME_BYTES: usize = 1024 * 1024;
pub const CHUNK_BYTES: usize = 64 * 1024;
pub const PRODUCT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub id: u64,
    pub protocol: u32,
    pub version: String,
    pub command: Command,
}

impl Request {
    pub fn new(id: u64, command: Command) -> Self {
        Self {
            id,
            protocol: PROTOCOL_VERSION,
            version: PRODUCT_VERSION.into(),
            command,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    Subscribe,
    Snapshot,
    ReadSnapshot {
        token: Id,
        offset: u64,
    },
    GetPreset {
        preset: Id,
    },
    SelectPreset {
        preset: Id,
    },
    SelectBrowse {
        preset: Id,
    },
    ToggleVisibility,
    SetVisibility {
        visible: bool,
    },
    BeginEdit {
        preset: Id,
        expected_revision: u64,
    },
    ReplacePreset {
        preset: Preset,
        expected_revision: u64,
    },
    PreviewPreset {
        preset: Preset,
        expected_revision: u64,
    },
    ClearPreview,
    EndEdit,
    CancelEdit,
    Undo,
    Redo,
    NewPreset {
        name: String,
    },
    AddPreset {
        preset: Preset,
    },
    DuplicatePreset {
        preset: Id,
    },
    DeletePreset {
        preset: Id,
        replacement: Id,
    },
    ReorderPresets {
        order: Vec<Id>,
    },
    SetFavorite {
        preset: Id,
        favorite: bool,
    },
    UpsertProfile {
        profile: Box<Profile>,
        expected_revision: u64,
    },
    SetBindings {
        profiles: Vec<BindingSet>,
        global_toggle: Option<InputChord>,
        controller_toggle: Option<GamepadControl>,
        expected_revision: u64,
    },
    SelectProfile {
        profile: Id,
    },
    DeleteProfile {
        profile: Id,
        replacement: Id,
    },
    SetSettings {
        settings: Settings,
        expected_revision: u64,
    },
    ReadStartup,
    SetStartup {
        enabled: bool,
    },
    #[cfg(target_os = "linux")]
    SetGameInput {
        enabled: bool,
    },
    #[cfg(target_os = "linux")]
    CaptureInput {
        token: Id,
        key: crate::InputKey,
        down: bool,
    },
    BeginCapture {
        token: Id,
        source: InputSource,
    },
    CancelCapture {
        token: Id,
    },
    BeginStaging {
        purpose: StagingPurpose,
    },
    PreviewImport {
        token: Id,
        preset_only: bool,
    },
    CommitStaging {
        token: Id,
        import_name: Option<String>,
    },
    DiscardStaging {
        token: Id,
    },
    ReadAsset {
        asset: Id,
        offset: u64,
    },
    Export {
        kind: ExportKind,
        destination: String,
    },
    Flush,
    RecoverBackup,
    ResetSettings,
    OpenDataDirectory,
    OpenGameBar,
    CheckUpdate,
    DownloadUpdate,
    CancelUpdate,
    InstallUpdate,
    Uninstall,
    OpenEditor,
    ConfirmQuit,
    CancelQuit,
    Quit {
        discard_unsaved: bool,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BindingSet {
    pub profile: Id,
    pub bindings: Vec<Binding>,
    pub actions: crate::ActionBindings,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StagingPurpose {
    Image,
    Document {
        preset: Id,
        expected_revision: u64,
        preview: bool,
    },
    Import {
        replace: bool,
    },
    ExportDraft {
        destination: String,
        format: DraftFormat,
    },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DraftFormat {
    Preset,
    Png,
    Svg,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ExportKind {
    Preset { preset: Id },
    Profile { profile: Id },
    All,
    Png { preset: Id },
    Svg { preset: Id },
    Recovery,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Reply {
    Ack {
        document_revision: Option<u64>,
    },
    Snapshot {
        token: Id,
        revision: u64,
        bytes: u64,
    },
    Chunk {
        #[serde(with = "chunk_bytes")]
        bytes: Vec<u8>,
        complete: bool,
    },
    Preset {
        preset: Preset,
    },
    Created {
        id: Id,
    },
    ImportPreview {
        token: Id,
        name: String,
        width: u32,
        height: u32,
        pixels: Vec<u8>,
    },
    Staging {
        token: Id,
        path: String,
        max_bytes: u64,
    },
    Asset {
        id: Id,
        width: u32,
        height: u32,
    },
    Status {
        status: EngineStatus,
    },
}

mod chunk_bytes {
    use std::borrow::Cow;

    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde::{Deserialize, Deserializer, Serializer};

    use super::CHUNK_BYTES;

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        if bytes.len() > CHUNK_BYTES {
            return Err(serde::ser::Error::custom("Chunk exceeds the size limit"));
        }
        serializer.serialize_str(&STANDARD.encode(bytes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        #[derive(Deserialize)]
        struct Encoded<'a>(#[serde(borrow)] Cow<'a, str>);

        let Encoded(encoded) = Encoded::deserialize(deserializer)?;
        if encoded.len() > CHUNK_BYTES.div_ceil(3) * 4 {
            return Err(serde::de::Error::custom(
                "Encoded chunk exceeds the size limit",
            ));
        }
        // The last quartet can encode up to two extra bytes with less padding.
        let mut bytes = vec![0; base64::decoded_len_estimate(encoded.len()).min(CHUNK_BYTES)];
        let len = STANDARD
            .decode_slice(encoded.as_bytes(), &mut bytes)
            .map_err(serde::de::Error::custom)?;
        bytes.truncate(len);
        Ok(bytes)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    pub id: u64,
    pub revision: u64,
    pub result: Result<Reply, ServiceError>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    Response(Response),
    Changed {
        revision: u64,
        document: Option<Id>,
        structure: bool,
        status: EngineStatus,
    },
    Captured {
        token: Id,
        chord: Option<InputChord>,
        cancelled: bool,
    },
    Update {
        status: UpdateStatus,
    },
    FocusEditor,
    PrepareClose {
        updating: bool,
    },
    CloseCancelled,
    Closing,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceError {
    pub code: ErrorCode,
    pub message: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    Invalid,
    Conflict,
    NotFound,
    Storage,
    Unavailable,
    Permission,
    VersionMismatch,
    Busy,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineStatus {
    pub revision: u64,
    /// The profile currently driving the overlay and input.
    pub active_profile: Id,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub automatic_profile: bool,
    pub selected_preset: Option<Id>,
    /// Master switch, independent of temporary visibility overrides.
    #[serde(default)]
    pub enabled: bool,
    pub visible: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub app_filter_hidden: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor_visible: Option<bool>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub app_filter_unavailable: bool,
    pub startup_enabled: Option<bool>,
    pub monitors: Vec<DisplayInfo>,
    pub widget: WidgetStatus,
    pub unsaved: bool,
    pub recovery_required: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub save_error: Option<String>,
    pub render_error: Option<String>,
    pub controller_error: Option<Box<str>>,
    #[cfg(target_os = "linux")]
    #[serde(default)]
    pub game_input: bool,
    #[cfg(target_os = "linux")]
    #[serde(default)]
    pub game_input_error: Option<Box<str>>,
    pub update: UpdateStatus,
}

impl EngineStatus {
    pub fn target_monitor(&self, preferred: Option<&str>) -> Option<&DisplayInfo> {
        preferred
            .and_then(|id| self.monitors.iter().find(|monitor| monitor.id == id))
            .or_else(|| self.monitors.iter().find(|monitor| monitor.primary))
            .or_else(|| self.monitors.first())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DisplayInfo {
    pub id: String,
    pub name: String,
    pub bounds: [i32; 4],
    pub primary: bool,
}

impl DisplayInfo {
    pub fn center(&self) -> [i32; 2] {
        let [left, top, right, bottom] = self.bounds;
        [left + (right - left) / 2, top + (bottom - top) / 2]
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WidgetStatus {
    pub installed: bool,
    #[serde(default)]
    pub window_open: bool,
    pub connected: bool,
    pub pinned: bool,
    pub visible: bool,
    pub click_through: bool,
    pub positioned: bool,
    pub dpi: u32,
}

impl WidgetStatus {
    pub const SETUP_REQUIRED: &'static str =
        "Run crosshair-rs Setup and select Xbox Game Bar widget";

    pub fn is_open(&self) -> bool {
        self.window_open || self.connected
    }

    /// Setup the user can finish before the engine prepares any pixels.
    pub fn setup_hint(&self) -> Option<&'static str> {
        if !self.installed {
            Some(Self::SETUP_REQUIRED)
        } else if !self.is_open() {
            Some("Open the crosshair widget in Game Bar and pin it")
        } else if !self.connected {
            Some("Press Win+G to check the widget’s pin")
        } else if !self.pinned {
            Some("Click the pin in the widget’s title bar")
        } else if !self.click_through {
            Some("Enable click-through in the Game Bar toolbar")
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdatePhase {
    #[default]
    Idle,
    Checking,
    Current,
    Available,
    Downloading,
    Ready,
    Installing,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateStatus {
    pub revision: u64,
    pub phase: UpdatePhase,
    pub current_version: String,
    pub version: Option<String>,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub error: Option<String>,
    pub restart_required: bool,
}

impl Default for UpdateStatus {
    fn default() -> Self {
        Self {
            revision: 0,
            phase: UpdatePhase::Idle,
            current_version: PRODUCT_VERSION.into(),
            version: None,
            downloaded: 0,
            total: None,
            error: None,
            restart_required: false,
        }
    }
}

pub fn write_frame(writer: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    let bytes = serde_json::to_vec(value).map_err(io::Error::other)?;
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Control message exceeds the limit",
        ));
    }
    writer.write_all(&(bytes.len() as u32).to_le_bytes())?;
    writer.write_all(&bytes)?;
    writer.flush()
}

pub fn read_frame<T: DeserializeOwned>(reader: &mut impl Read) -> io::Result<T> {
    let mut length = [0; 4];
    reader.read_exact(&mut length)?;
    let length = u32::from_le_bytes(length) as usize;
    if length == 0 || length > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid control message length",
        ));
    }
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes)?;
    serde_json::from_slice(&bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_bar_setup_follows_live_prerequisites_before_position_is_known() {
        let mut widget = WidgetStatus::default();
        assert_eq!(
            widget.setup_hint(),
            Some("Run crosshair-rs Setup and select Xbox Game Bar widget")
        );
        widget.installed = true;
        assert_eq!(
            widget.setup_hint(),
            Some("Open the crosshair widget in Game Bar and pin it")
        );
        widget.window_open = true;
        assert_eq!(
            widget.setup_hint(),
            Some("Press Win+G to check the widget’s pin")
        );
        widget.connected = true;
        assert_eq!(
            widget.setup_hint(),
            Some("Click the pin in the widget’s title bar")
        );
        widget.pinned = true;
        assert_eq!(
            widget.setup_hint(),
            Some("Enable click-through in the Game Bar toolbar")
        );
        widget.click_through = true;
        assert_eq!(widget.setup_hint(), None);
    }

    #[test]
    fn engine_status_keeps_master_enabled_separate_from_effective_visibility() {
        let status = EngineStatus {
            enabled: true,
            visible: false,
            ..Default::default()
        };
        let mut encoded = serde_json::to_value(&status).unwrap();
        let restored: EngineStatus = serde_json::from_value(encoded.clone()).unwrap();
        assert!(restored.enabled);
        assert!(!restored.visible);
        encoded.as_object_mut().unwrap().remove("enabled");
        let placeholder: EngineStatus = serde_json::from_value(encoded).unwrap();
        assert!(!placeholder.enabled);
        assert!(!EngineStatus::default().enabled);
    }

    #[test]
    fn framing_rejects_oversize_before_reading_payload() {
        let mut header = ((MAX_FRAME_BYTES + 1) as u32)
            .to_le_bytes()
            .as_slice()
            .to_owned();
        assert_eq!(
            read_frame::<Request>(&mut header.as_slice())
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
        header = vec![0, 0, 0, 0];
        assert!(read_frame::<Request>(&mut header.as_slice()).is_err());
    }

    #[test]
    fn chunk_frames_preserve_bytes_and_completion() {
        let full: Vec<u8> = (0..=255).cycle().take(CHUNK_BYTES).collect();
        for (expected, done) in [(full, false), (vec![251, 255], true), (vec![], true)] {
            let message = ServerMessage::Response(Response {
                id: 17,
                revision: 42,
                result: Ok(Reply::Chunk {
                    bytes: expected.clone(),
                    complete: done,
                }),
            });
            let mut frame = Vec::new();
            write_frame(&mut frame, &message).unwrap();
            let ServerMessage::Response(Response {
                id: 17,
                revision: 42,
                result: Ok(Reply::Chunk { bytes, complete }),
            }) = read_frame(&mut frame.as_slice()).unwrap()
            else {
                panic!("Unexpected chunk response");
            };
            assert_eq!(bytes, expected);
            assert_eq!(complete, done);
        }
    }

    #[test]
    fn chunk_wire_format_requires_standard_padded_base64() {
        let reply = Reply::Chunk {
            bytes: vec![251, 255],
            complete: true,
        };
        let mut wire = serde_json::to_value(&reply).unwrap();
        assert_eq!(
            wire,
            serde_json::json!({"type": "chunk", "bytes": "+/8=", "complete": true})
        );
        assert!(serde_json::from_value::<Reply>(wire.clone()).is_ok());
        for invalid in ["-_8=", "+/8", "+/9=", "AA=A", "!!!!"] {
            wire["bytes"] = invalid.into();
            assert!(serde_json::from_value::<Reply>(wire.clone()).is_err());
        }
        wire["bytes"] = serde_json::json!([251, 255]);
        assert!(serde_json::from_value::<Reply>(wire).is_err());
    }

    #[test]
    fn chunk_rejects_oversize_before_writing_and_on_decode() {
        use base64::{Engine, engine::general_purpose::STANDARD};

        let mut frame = Vec::new();
        let reply = Reply::Chunk {
            bytes: vec![0; CHUNK_BYTES + 1],
            complete: true,
        };
        assert!(write_frame(&mut frame, &reply).is_err());
        assert!(frame.is_empty());

        for extra in 1..=3 {
            let bytes = STANDARD.encode(vec![0; CHUNK_BYTES + extra]);
            let wire = serde_json::json!({"type": "chunk", "bytes": bytes, "complete": true});
            frame.clear();
            write_frame(&mut frame, &wire).unwrap();
            assert_eq!(
                read_frame::<Reply>(&mut frame.as_slice())
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::InvalidData
            );
        }
    }

    #[test]
    fn round_trip_and_truncation() {
        let mut bytes = Vec::new();
        write_frame(&mut bytes, &Request::new(17, Command::ToggleVisibility)).unwrap();
        let parsed: Request = read_frame(&mut bytes.as_slice()).unwrap();
        assert_eq!(parsed.id, 17);
        assert!(matches!(parsed.command, Command::ToggleVisibility));
        bytes.pop();
        assert_eq!(
            read_frame::<Request>(&mut bytes.as_slice())
                .unwrap_err()
                .kind(),
            io::ErrorKind::UnexpectedEof
        );
    }
}
