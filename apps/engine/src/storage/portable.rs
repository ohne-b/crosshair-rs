use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, BufReader, Read, Write},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD, write::EncoderWriter};
use crosshair_core::{
    AppState, Asset, Content, Id, MAX_ASSET_BYTES, MAX_CONFIG_BYTES, MAX_PORTABLE_BYTES, Profile,
    Settings, migrate_state, protocol::ExportKind, validate_state,
};
use crosshair_renderer::{AssetData, Renderer};
use serde::{
    Deserialize, Serialize,
    de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor},
};
use sha2::{Digest, Sha256};

use super::{
    Store, assets,
    state::{atomic_write, atomic_write_bytes, open_read},
};

const FORMAT: &str = "crosshair-rs";
const VERSION: u32 = crosshair_core::SCHEMA_VERSION;
const RECORD_LIMIT: u64 = MAX_ASSET_BYTES.div_ceil(3) * 4 + 1024;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Preset,
    Profile,
    All,
}

struct Imported {
    kind: Kind,
    state: AppState,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Embedded {
    id: Id,
    data: String,
}

#[derive(Default)]
struct StagedAssets {
    files: BTreeMap<Id, (PathBuf, Asset)>,
}
impl StagedAssets {
    fn read(&self, id: Id) -> Result<AssetData> {
        let (path, metadata) = self
            .files
            .get(&id)
            .context("Imported asset bytes are missing")?;
        assets::read_verified_asset(path, metadata).map_err(|_| {
            anyhow::anyhow!("An imported image is missing or has changed. Retry the import.")
        })
    }
}

impl Drop for StagedAssets {
    fn drop(&mut self) {
        for (path, _) in self.files.values() {
            let _ = fs::remove_file(path);
        }
    }
}

impl Store {
    pub fn export(
        &self,
        state: &AppState,
        kind: ExportKind,
        destination: &Path,
        renderer: &mut Renderer,
    ) -> Result<()> {
        let destination = self.export_destination(destination)?;
        if matches!(kind, ExportKind::Recovery) && self.load().is_err() {
            return atomic_write(&destination, |writer| {
                let mut writer = LimitWriter { writer, bytes: 0 };
                writer.write_all(
                    b"{\"format\":\"crosshair-rs-recovery\",\"version\":1,\"ram_state\":",
                )?;
                validate_state(state)?;
                serde_json::to_writer(&mut writer, state)?;
                writer.write_all(b",\"files\":[")?;
                for (index, (name, path, limit)) in self.recovery_files()?.into_iter().enumerate() {
                    if index > 0 {
                        writer.write_all(b",")?;
                    }
                    let mut file = open_read(&path)?;
                    ensure!(
                        file.metadata()?.len() <= limit,
                        "Recovery source exceeds its size limit; originals were preserved"
                    );
                    writer.write_all(b"{\"path\":")?;
                    serde_json::to_writer(&mut writer, &name)?;
                    writer.write_all(b",\"data\":\"")?;
                    {
                        let mut encoder = EncoderWriter::new(&mut writer, &STANDARD);
                        io::copy(&mut file, &mut encoder)?;
                        encoder.finish()?;
                    }
                    writer.write_all(b"\"}")?;
                }
                writer.write_all(b"]}")?;
                Ok(())
            });
        }
        if let ExportKind::Png { preset } | ExportKind::Svg { preset } = kind {
            let preset = state.preset(preset).context("Preset does not exist")?;
            let bytes = if matches!(kind, ExportKind::Svg { .. }) {
                renderer.to_svg(preset, 1.0, &|id| self.read_asset(state, id))?
            } else {
                renderer
                    .render(preset, 1.0, &|id| self.read_asset(state, id))?
                    .to_png()?
            };
            return atomic_write_bytes(&destination, &bytes);
        }
        let (kind, state) = select_export(state, kind)?;
        atomic_write(&destination, |writer| {
            write_portable(self, &state, kind, writer)
        })
    }

    pub fn create_backup(&self, state: &AppState) -> Result<PathBuf> {
        super::state::regular_path(&self.root.join("backups"), true)?;
        let destination = self
            .root
            .join("backups")
            .join(format!("data-{}.json", Id::new_v4()));
        atomic_write(&destination, |writer| {
            write_portable(self, state, Kind::All, writer)
        })?;
        Ok(destination)
    }
}

fn select_export(state: &AppState, kind: ExportKind) -> Result<(Kind, AppState)> {
    validate_state(state)?;
    let mut result = state.clone();
    let kind = match kind {
        ExportKind::All => {
            // Window decoration belongs to the local desktop, not the portable library.
            result.settings.linux_system_title_bar = false;
            return Ok((Kind::All, result));
        }
        ExportKind::Recovery => return Ok((Kind::All, result)),
        ExportKind::Preset { preset } => {
            result.presets = vec![
                state
                    .preset(preset)
                    .context("Preset does not exist")?
                    .clone(),
            ];
            result.profiles = vec![Profile::new("Imported", preset)];
            Kind::Preset
        }
        ExportKind::Profile { profile } => {
            let profile = state
                .profiles
                .iter()
                .find(|candidate| candidate.id == profile)
                .context("Profile does not exist")?
                .clone();
            let ids: BTreeSet<_> = profile.referenced_presets().collect();
            result.presets.retain(|preset| ids.contains(&preset.id));
            result.profiles = vec![profile];
            Kind::Profile
        }
        ExportKind::Png { .. } | ExportKind::Svg { .. } => {
            unreachable!("Image export has a separate encoder")
        }
    };
    result.active_profile = result.profiles[0].id;
    result.settings = Settings {
        global_toggle: None,
        ..Default::default()
    };
    result.base_visible = true;
    result.revision = 0;
    let assets: BTreeSet<_> = result
        .presets
        .iter()
        .flat_map(|preset| &preset.layers)
        .filter_map(|layer| layer.content.asset_id())
        .collect();
    result.assets.retain(|id, _| assets.contains(id));
    validate_state(&result)?;
    Ok((kind, result))
}

fn write_portable(store: &Store, state: &AppState, kind: Kind, writer: &mut File) -> Result<()> {
    validate_state(state)?;
    let mut writer = LimitWriter { writer, bytes: 0 };
    write!(
        writer,
        "{{\"format\":\"crosshair-rs\",\"version\":{VERSION},\"kind\":"
    )?;
    serde_json::to_writer(&mut writer, &kind)?;
    writer.write_all(b",\"state\":")?;
    serde_json::to_writer(&mut writer, state)?;
    writer.write_all(b",\"assets\":[")?;
    for (index, &id) in state.assets.keys().enumerate() {
        if index > 0 {
            writer.write_all(b",")?;
        }
        let data = store.read_asset(state, id)?;
        writer.write_all(b"{\"id\":")?;
        serde_json::to_writer(&mut writer, &id)?;
        writer.write_all(b",\"data\":\"")?;
        {
            let mut encoder = EncoderWriter::new(&mut writer, &STANDARD);
            encoder.write_all(&data.bytes)?;
            encoder.finish()?;
        }
        writer.write_all(b"\"}")?;
    }
    writer.write_all(b"]}")?;
    Ok(())
}

struct LimitWriter<'a> {
    writer: &'a mut File,
    bytes: u64,
}
impl Write for LimitWriter<'_> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        if self.bytes.saturating_add(buffer.len() as u64) > MAX_PORTABLE_BYTES {
            return Err(io::Error::other("Portable JSON exceeds 512 MiB"));
        }
        let count = self.writer.write(buffer)?;
        self.bytes += count as u64;
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}

pub(super) struct Preview {
    // Keep write and delete sharing disabled on Windows until the lease ends.
    _file: File,
    digest: [u8; 32],
}

pub(super) fn import(
    store: &Store,
    file: File,
    current: &AppState,
    replace: bool,
    import_name: Option<String>,
    preview: Option<&Preview>,
    renderer: &mut Renderer,
) -> Result<AppState> {
    let (mut imported, staged, digest) = decode(store, &file, replace, renderer)?;
    ensure!(
        preview.is_none_or(|preview| preview.digest == digest),
        "The file changed after preview. Retry the import."
    );
    if let Some(name) = import_name {
        ensure!(
            matches!(imported.kind, Kind::Preset),
            "Only a single crosshair can be renamed"
        );
        imported.state.presets[0].name = name;
    }
    merge_import(store, current, imported, staged, replace, renderer)
}

pub(super) type Thumbnail = Option<(String, crosshair_renderer::Raster)>;

pub(super) fn preview(
    store: &Store,
    file: File,
    preset_only: bool,
    renderer: &mut Renderer,
) -> Result<(Preview, Thumbnail)> {
    let (imported, staged, digest) = decode(store, &file, false, renderer)?;
    let preview = Preview {
        _file: file,
        digest,
    };
    if !matches!(imported.kind, Kind::Preset) {
        ensure!(!preset_only, "The attachment is not a crosshair preset");
        return Ok((preview, None));
    }
    let preset = &imported.state.presets[0];
    let raster = Renderer::new()?
        .render(preset, 1.0, &|id| staged.read(id))?
        .thumbnail(96, 1.0)?;
    Ok((preview, Some((preset.name.clone(), raster))))
}

// Hash the same chunks the decoder consumes, even when the file can be edited in place.
struct ImportReader<'a> {
    file: &'a File,
    digest: Sha256,
}

impl Read for ImportReader<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.file.read(buffer)?;
        self.digest.update(&buffer[..count]);
        Ok(count)
    }
}

fn decode(
    store: &Store,
    file: &File,
    replace: bool,
    renderer: &mut Renderer,
) -> Result<(Imported, StagedAssets, [u8; 32])> {
    ensure!(
        file.metadata()?.len() <= MAX_PORTABLE_BYTES,
        "Portable JSON exceeds 512 MiB"
    );
    let quota = Rc::new(Cell::new(MAX_CONFIG_BYTES as u64 + 1024));
    let mut source = ImportReader {
        file,
        digest: Sha256::new(),
    };
    let reader = LimitReader {
        reader: BufReader::new(&mut source),
        component: quota.clone(),
        total: 0,
    };
    let mut decoder = serde_json::Deserializer::from_reader(reader);
    let mut staged = StagedAssets::default();
    let imported = PortableSeed {
        store,
        renderer,
        quota: quota.clone(),
        staged: &mut staged,
    }
    .deserialize(&mut decoder)?;
    quota.set(MAX_PORTABLE_BYTES);
    decoder.end()?;
    validate_state(&imported.state)?;
    ensure!(
        !replace || matches!(imported.kind, Kind::All),
        "Replace requires an all-data backup"
    );
    match imported.kind {
        Kind::Preset => ensure!(
            imported.state.presets.len() == 1 && imported.state.profiles.len() == 1,
            "Preset export contains unrelated documents"
        ),
        Kind::Profile => ensure!(
            imported.state.profiles.len() == 1,
            "Profile export contains multiple profiles"
        ),
        Kind::All => {}
    }
    ensure!(
        staged.files.len() == imported.state.assets.len(),
        "Embedded assets do not match the document index"
    );
    for (id, metadata) in &imported.state.assets {
        ensure!(
            staged
                .files
                .get(id)
                .is_some_and(|(_, actual)| actual == metadata),
            "Embedded image metadata or checksum does not match its content"
        );
    }
    Ok((imported, staged, source.digest.finalize().into()))
}

fn merge_import(
    store: &Store,
    current: &AppState,
    imported: Imported,
    staged: StagedAssets,
    replace: bool,
    renderer: &mut Renderer,
) -> Result<AppState> {
    let (candidate, mappings) = merge(current, imported.state, imported.kind, replace)?;
    validate_state(&candidate)?;
    // A merge appends presets and profiles without modifying existing ones.
    // Recheck old presets only at newly reachable scales. Replacements check every pair.
    let scales = super::render_scales(&candidate);
    let new_scales: BTreeSet<_> = scales
        .difference(&super::render_scales(current))
        .copied()
        .collect();
    let source = |id| -> Result<AssetData> {
        if current.assets.contains_key(&id) {
            return store.read_asset(current, id);
        }
        let original = mappings
            .iter()
            .find_map(|(old, new)| (*new == id).then_some(old))
            .context("Imported asset mapping is missing")?;
        staged.read(*original)
    };
    for (index, preset) in candidate.presets.iter().enumerate() {
        let required = if replace || index >= current.presets.len() {
            &scales
        } else {
            &new_scales
        };
        crate::overlay::render::validate_preset_scales(renderer, preset, required, &source)?;
    }
    if replace {
        store.create_backup(current)?;
    }
    for (old, new) in mappings {
        if current.assets.contains_key(&new) {
            store.read_asset(current, new)?;
        } else {
            store.adopt(new, &staged.read(old)?)?;
        }
    }
    Ok(candidate)
}

fn merge(
    current: &AppState,
    mut imported: AppState,
    kind: Kind,
    replace: bool,
) -> Result<(AppState, BTreeMap<Id, Id>)> {
    let mut assets = BTreeMap::new();
    let mut mappings = BTreeMap::new();
    for (&old, asset) in &imported.assets {
        let id = if let Some((&id, existing)) = current
            .assets
            .iter()
            .find(|(_, candidate)| candidate.sha256 == asset.sha256)
        {
            ensure!(existing == asset, "Duplicate image metadata does not match");
            id
        } else {
            Id::new_v4()
        };
        mappings.insert(old, id);
        assets.insert(id, asset.clone());
    }
    let presets: HashMap<_, _> = imported
        .presets
        .iter()
        .map(|preset| (preset.id, Id::new_v4()))
        .collect();
    for preset in &mut imported.presets {
        preset.id = presets[&preset.id];
        preset.revision = 0;
        preset.modified_order = current
            .revision
            .checked_add(1)
            .context("Revision counter is exhausted")?;
        for layer in &mut preset.layers {
            layer.id = Id::new_v4();
            let image = match &mut layer.content {
                Content::Image(image) => Some(image),
                Content::Crosshair(crosshair) => {
                    if let crosshair_core::ArmShape::Image(image) = &mut crosshair.shape {
                        Some(image)
                    } else {
                        None
                    }
                }
                _ => None,
            };
            if let Some(image) = image {
                image.asset = *mappings
                    .get(&image.asset)
                    .context("Image reference is missing")?;
            }
        }
    }
    for profile in &mut imported.profiles {
        let old = profile.id;
        profile.id = Id::new_v4();
        if imported.active_profile == old {
            imported.active_profile = profile.id;
        }
        ensure!(
            profile
                .referenced_presets()
                .all(|id| presets.contains_key(&id)),
            "Preset reference is missing"
        );
        profile.remap_presets(|id| presets[&id]);
        for position in &mut profile.positions {
            position.id = Id::new_v4();
        }
        for binding in &mut profile.bindings {
            binding.id = Id::new_v4();
        }
    }
    imported.assets = assets;
    let mut candidate = if replace {
        imported.settings.linux_system_title_bar = current.settings.linux_system_title_bar;
        imported
    } else {
        let mut result = current.clone();
        result.presets.extend(imported.presets);
        if !matches!(kind, Kind::Preset) {
            result.profiles.extend(imported.profiles);
        }
        result.assets.extend(imported.assets);
        result
    };
    candidate.revision = current
        .revision
        .checked_add(1)
        .context("Revision counter is exhausted")?;
    Ok((candidate, mappings))
}

struct LimitReader<R> {
    reader: R,
    component: Rc<Cell<u64>>,
    total: u64,
}
impl<R: Read> Read for LimitReader<R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let available = self
            .component
            .get()
            .min(MAX_PORTABLE_BYTES.saturating_sub(self.total));
        if available == 0 {
            let mut extra = [0u8; 1];
            if self.reader.read(&mut extra)? == 0 {
                return Ok(0);
            }
            return Err(io::Error::other(
                "JSON component or document exceeds its size limit",
            ));
        }
        let length = bytes.len().min(available as usize);
        let count = self.reader.read(&mut bytes[..length])?;
        self.total += count as u64;
        self.component.set(self.component.get() - count as u64);
        Ok(count)
    }
}

struct PortableSeed<'a> {
    store: &'a Store,
    renderer: &'a mut Renderer,
    quota: Rc<Cell<u64>>,
    staged: &'a mut StagedAssets,
}
impl<'de> DeserializeSeed<'de> for PortableSeed<'_> {
    type Value = Imported;
    fn deserialize<D: de::Deserializer<'de>>(
        self,
        decoder: D,
    ) -> std::result::Result<Self::Value, D::Error> {
        decoder.deserialize_map(self)
    }
}
impl<'de> Visitor<'de> for PortableSeed<'_> {
    type Value = Imported;
    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("a versioned crosshair-rs portable document")
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> std::result::Result<Imported, M::Error> {
        let mut format = None;
        let mut version = None;
        let mut kind = None;
        let mut state = None;
        let mut assets_seen = false;
        loop {
            self.quota.set(MAX_CONFIG_BYTES as u64 + 1024);
            let Some(key) = map.next_key::<String>()? else {
                break;
            };
            match key.as_str() {
                "format" if format.is_none() => format = Some(map.next_value::<String>()?),
                "version" if version.is_none() => version = Some(map.next_value::<u32>()?),
                "kind" if kind.is_none() => kind = Some(map.next_value::<Kind>()?),
                "state" if state.is_none() => state = Some(map.next_value::<AppState>()?),
                "assets" if !assets_seen => {
                    assets_seen = true;
                    map.next_value_seed(AssetSeed {
                        store: self.store,
                        renderer: self.renderer,
                        quota: self.quota.clone(),
                        staged: self.staged,
                    })?;
                }
                "format" | "version" | "kind" | "state" | "assets" => {
                    return Err(de::Error::custom("Duplicate portable document field"));
                }
                _ => {
                    map.next_value::<de::IgnoredAny>()?;
                }
            }
        }
        if format.as_deref() != Some(FORMAT) || !matches!(version, Some(1..=VERSION)) {
            return Err(de::Error::custom(
                "Unsupported portable document format or version",
            ));
        }
        if !assets_seen {
            return Err(de::Error::missing_field("assets"));
        }
        let state = state.ok_or_else(|| de::Error::missing_field("state"))?;
        if Some(state.schema_version) != version {
            return Err(de::Error::custom(
                "Portable and state versions do not match",
            ));
        }
        Ok(Imported {
            kind: kind.ok_or_else(|| de::Error::missing_field("kind"))?,
            state: migrate_state(state).map_err(de::Error::custom)?,
        })
    }
}

fn asset_index_bytes(previous: usize, metadata: &Asset) -> Result<usize> {
    // Compact AppState.assets uses a quoted hyphenated UUID and a colon.
    // Count both braces on the first entry and one comma thereafter.
    let key = 36 + 3;
    let delimiters = if previous == 0 { 2 } else { 1 };
    let bytes = previous + delimiters + key + serde_json::to_vec(metadata)?.len();
    ensure!(
        bytes <= MAX_CONFIG_BYTES,
        "Embedded asset index exceeds 8 MiB"
    );
    Ok(bytes)
}

struct AssetSeed<'a> {
    store: &'a Store,
    renderer: &'a mut Renderer,
    quota: Rc<Cell<u64>>,
    staged: &'a mut StagedAssets,
}
impl<'de> DeserializeSeed<'de> for AssetSeed<'_> {
    type Value = ();
    fn deserialize<D: de::Deserializer<'de>>(
        self,
        decoder: D,
    ) -> std::result::Result<(), D::Error> {
        decoder.deserialize_seq(self)
    }
}
impl<'de> Visitor<'de> for AssetSeed<'_> {
    type Value = ();
    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("a bounded sequence of embedded images")
    }
    fn visit_seq<S: SeqAccess<'de>>(self, mut sequence: S) -> std::result::Result<(), S::Error> {
        let mut metadata_bytes = 0usize;
        loop {
            self.quota.set(RECORD_LIMIT);
            let Some(record) = sequence.next_element::<Embedded>()? else {
                break;
            };
            let result = (|| -> Result<()> {
                ensure!(
                    !record.id.is_nil() && !self.staged.files.contains_key(&record.id),
                    "Duplicate or invalid embedded asset ID"
                );
                ensure!(
                    record.data.len() as u64 <= MAX_ASSET_BYTES.div_ceil(3) * 4,
                    "Embedded image exceeds 8 MiB"
                );
                let bytes = STANDARD.decode(record.data)?;
                let (data, metadata) = assets::inspect(Arc::from(bytes), self.renderer)?;
                metadata_bytes = asset_index_bytes(metadata_bytes, &metadata)?;
                let path = self.store.staging_path(Id::new_v4());
                let mut file = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&path)?;
                self.staged.files.insert(record.id, (path, metadata));
                file.write_all(&data.bytes)?;
                file.sync_all()?;
                Ok(())
            })();
            result.map_err(de::Error::custom)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_index_charges_the_compact_asset_map_size() -> Result<()> {
        let asset = Asset {
            sha256: "a".repeat(64),
            kind: crosshair_core::AssetKind::Svg,
            source_bytes: 100,
            width: 8,
            height: 6,
        };
        let mut map = BTreeMap::from([(Id::new_v4(), &asset)]);
        let first = serde_json::to_vec(&map)?.len();
        assert_eq!(asset_index_bytes(0, &asset)?, first);
        map.insert(Id::new_v4(), &asset);
        let next = serde_json::to_vec(&map)?.len() - first;
        let previous = MAX_CONFIG_BYTES - next;
        assert_eq!(asset_index_bytes(previous, &asset)?, MAX_CONFIG_BYTES);
        assert_eq!(
            asset_index_bytes(previous + 1, &asset)
                .unwrap_err()
                .to_string(),
            "Embedded asset index exceeds 8 MiB"
        );
        Ok(())
    }

    #[test]
    fn extracted_image_rejects_same_size_substitution() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let id = Id::new_v4();
        let path = directory.path().join(id.to_string());
        let svg = "<svg xmlns='http://www.w3.org/2000/svg' width='8' height='6'><rect width='8' height='6' fill='red'/></svg>";
        let (_, asset) = assets::inspect(Arc::from(svg.as_bytes()), &mut Renderer::new()?)?;
        let mut staged = StagedAssets::default();
        staged.files.insert(id, (path.clone(), asset));
        fs::write(&path, svg)?;
        assert_eq!(&*staged.read(id)?.bytes, svg.as_bytes());
        fs::write(&path, svg.replace("red", "tan"))?;
        assert!(staged.read(id).is_err());
        drop(staged);
        assert!(!path.exists());
        Ok(())
    }

    #[test]
    fn svg_export_is_self_contained_and_failed_export_preserves_destination() -> Result<()> {
        let data = tempfile::tempdir()?;
        let output = tempfile::tempdir()?;
        let store = Store::open(data.path())?;
        let mut renderer = Renderer::new()?;
        let mut state = AppState::default();
        let path = output.path().join("crosshair.svg");
        let kind = ExportKind::Svg {
            preset: state.presets[0].id,
        };
        store.export(&state, kind.clone(), &path, &mut renderer)?;
        let exported = fs::read(&path)?;
        let svg = std::str::from_utf8(&exported)?;
        assert!(svg.starts_with("<svg"));
        assert!(svg.contains("<path"));
        assert!(!svg.contains("<image"));
        assert!(!svg.contains("<text"));
        state.presets[0].layers[0].content = Content::Rectangle(crosshair_core::Rectangle {
            width: 1024.0,
            height: 2.0,
            ..Default::default()
        });
        state.presets[0].layers[0].effects.blur = 1.0;
        assert!(store.export(&state, kind, &path, &mut renderer).is_err());
        assert_eq!(fs::read(&path)?, exported);
        assert!(
            store
                .export(
                    &state,
                    ExportKind::Svg {
                        preset: Id::new_v4()
                    },
                    &path,
                    &mut renderer
                )
                .is_err()
        );
        assert_eq!(fs::read(&path)?, exported);
        Ok(())
    }
}
