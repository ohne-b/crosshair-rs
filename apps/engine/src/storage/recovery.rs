use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Result, ensure};
use crosshair_core::{
    AppState, Id, MAX_ASSET_BYTES, MAX_CONFIG_BYTES, MAX_PORTABLE_BYTES, validate_state,
};

use super::{
    Store,
    state::{atomic_write, open_read, regular_path},
};

// Live, backup and in-memory states can have disjoint asset indexes. Each
// entry uses at least a 36-byte UUID and a 64-byte SHA-256 string in JSON.
const MAX_RECOVERY_FILES: usize = 2 + 3 * (MAX_CONFIG_BYTES / (36 + 64));

fn check_source(path: &Path, collected: usize) -> Result<()> {
    ensure!(
        collected < MAX_RECOVERY_FILES,
        "Recovery contains too many source files; originals were preserved"
    );
    regular_path(path, false)
}

impl Store {
    pub(super) fn recovery_files(&self) -> Result<Vec<(String, PathBuf, u64)>> {
        let mut files = Vec::new();
        for name in ["state.json", "state.backup.json"] {
            let path = self.root.join(name);
            if path.try_exists()? {
                check_source(&path, files.len())?;
                files.push((name.into(), path, MAX_CONFIG_BYTES as u64));
            }
        }
        regular_path(&self.root.join("assets"), true)?;
        for entry in fs::read_dir(self.root.join("assets"))? {
            let entry = entry?;
            if let Ok(id) = Id::parse_str(&entry.file_name().to_string_lossy()) {
                let path = entry.path();
                check_source(&path, files.len())?;
                files.push((format!("assets/{id}"), path, MAX_ASSET_BYTES));
            }
        }
        Ok(files)
    }

    /// Retains original bytes even when their JSON or image content is corrupt.
    pub fn preserve_recovery(&self) -> Result<PathBuf> {
        let files = self.recovery_files()?;
        let destination = self.root.join(format!("recovery-{}", Id::new_v4()));
        fs::create_dir(&destination)?;
        fs::create_dir(destination.join("assets"))?;
        let mut copied = Vec::new();
        let result = (|| {
            let mut total = 0u64;
            for (name, source, limit) in files {
                let mut file = open_read(&source)?;
                let length = file.metadata()?.len();
                total = total.saturating_add(length);
                ensure!(
                    length <= limit && total <= MAX_PORTABLE_BYTES,
                    "Recovery sources exceed the bounded backup limit; originals were preserved"
                );
                let target = destination.join(name);
                atomic_write(&target, |writer| {
                    std::io::copy(&mut file, writer)?;
                    Ok(())
                })?;
                copied.push(target);
            }
            Ok(destination.clone())
        })();
        if result.is_err() {
            for file in copied {
                let _ = fs::remove_file(file);
            }
            let _ = fs::remove_dir(destination.join("assets"));
            let _ = fs::remove_dir(&destination);
        }
        result
    }

    /// Explicit reset is the only operation allowed to replace unreadable live
    /// settings, and only after both durable bytes and pending RAM data are safe.
    #[cfg(test)]
    pub fn reset(&self, current: &AppState) -> Result<AppState> {
        let state = self.prepare_reset(current)?;
        self.install_recovery(&state)?;
        Ok(state)
    }

    pub fn prepare_reset(&self, current: &AppState) -> Result<AppState> {
        validate_state(current)?;
        let preserved = self.preserve_recovery()?;
        atomic_write(&preserved.join("ram-state.json"), |writer| {
            serde_json::to_writer(writer, current)?;
            Ok(())
        })?;
        // Missing/corrupt sources cannot form a valid portable backup. The raw
        // directory plus RAM metadata preserves everything that still exists.
        if self.verify_assets(current, true).is_ok() {
            self.create_backup(current)?;
        }
        let state = AppState {
            revision: current
                .revision
                .checked_add(1)
                .ok_or_else(|| anyhow::anyhow!("Revision counter is exhausted"))?,
            ..Default::default()
        };
        Ok(state)
    }

    pub fn install_recovery(&self, state: &AppState) -> Result<()> {
        validate_state(state)?;
        self.verify_assets(state, true)?;
        atomic_write(&self.root.join("state.json"), |writer| {
            serde_json::to_writer(writer, state)?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosshair_core::{Asset, AssetKind};

    #[test]
    fn recovery_accepts_disjoint_large_indexes_and_bounds_collection() -> Result<()> {
        let mut state = AppState::default();
        for index in 1..=44_000 {
            state.assets.insert(
                Id::from_u128(index),
                Asset {
                    sha256: format!("{index:064x}"),
                    kind: AssetKind::Png,
                    source_bytes: 128,
                    width: 1,
                    height: 1,
                },
            );
        }
        validate_state(&state)?;

        // Check a retained asset after both JSON files and three full indexes.
        let file = tempfile::NamedTempFile::new()?;
        check_source(file.path(), 2 + 3 * state.assets.len())?;
        check_source(file.path(), MAX_RECOVERY_FILES - 1)?;
        assert_eq!(
            check_source(file.path(), MAX_RECOVERY_FILES)
                .unwrap_err()
                .to_string(),
            "Recovery contains too many source files; originals were preserved"
        );
        Ok(())
    }
}
