use std::{cmp::Ordering, collections::BTreeSet};

use serde::{Deserialize, Serialize};

use crate::ValidationError;

const MAX_APPS: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppFilterMode {
    #[default]
    Everywhere,
    Only,
    Except,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppFilter {
    pub mode: AppFilterMode,
    pub apps: Vec<String>,
}

impl AppFilter {
    pub(crate) fn is_default(&self) -> bool {
        self.mode == AppFilterMode::Everywhere && self.apps.is_empty()
    }

    pub fn constant_visibility(&self) -> Option<bool> {
        match self.mode {
            AppFilterMode::Everywhere => Some(true),
            AppFilterMode::Only if self.apps.is_empty() => Some(false),
            AppFilterMode::Except if self.apps.is_empty() => Some(true),
            _ => None,
        }
    }

    pub fn allows(&self, executable: Option<&str>) -> bool {
        self.constant_visibility().unwrap_or_else(|| {
            executable.is_some_and(|name| self.contains(name) == (self.mode == AppFilterMode::Only))
        })
    }

    pub fn contains(&self, executable: &str) -> bool {
        self.apps
            .iter()
            .any(|app| compare_executables(app, executable).is_eq())
    }

    pub fn add(&mut self, executable: &str) -> Result<bool, ValidationError> {
        validate_executable(executable)?;
        if self.contains(executable) {
            return Ok(false);
        }
        check_count(self.apps.len() + 1)?;
        self.apps.push(executable.to_owned());
        Ok(true)
    }

    pub(crate) fn validate(&self) -> Result<(), ValidationError> {
        check_count(self.apps.len())?;
        let mut seen = BTreeSet::new();
        for app in &self.apps {
            validate_executable(app)?;
            if !seen.insert(folded(app).collect::<String>()) {
                return Err(ValidationError::new("app_filter.apps", "duplicate app"));
            }
        }
        Ok(())
    }
}

fn check_count(count: usize) -> Result<(), ValidationError> {
    if count > MAX_APPS {
        return Err(ValidationError::new("app_filter.apps", "at most 256 apps"));
    }
    Ok(())
}

// Keep one character per filename character. For example, Straße.exe and Strasse.exe
// can be two different Windows executables.
fn folded(name: &str) -> impl Iterator<Item = char> + '_ {
    name.chars().map(|ch| {
        let mut upper = ch.to_uppercase();
        let first = upper.next().unwrap();
        if upper.next().is_none() { first } else { ch }
    })
}

pub fn compare_executables(left: &str, right: &str) -> Ordering {
    folded(left).cmp(folded(right))
}

pub fn validate_executable(name: &str) -> Result<(), ValidationError> {
    let has_suffix = name
        .rsplit_once('.')
        .is_some_and(|(stem, ext)| !stem.is_empty() && ext.eq_ignore_ascii_case("exe"));
    if !has_suffix
        || name.encode_utf16().count() > 255
        || name.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
        || name.chars().any(char::is_control)
        || is_device_name(name.split('.').next().unwrap_or_default())
    {
        return Err(ValidationError::new(
            "app_filter.apps",
            "expected a valid .exe filename",
        ));
    }
    Ok(())
}

fn is_device_name(stem: &str) -> bool {
    let stem = stem.trim_end_matches(' ').to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
    ) || stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|port| {
            matches!(
                port,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AppState, Settings, validate_state};
    use AppFilterMode::*;

    #[test]
    fn focus_rules_cover_constant_and_unknown_foregrounds() {
        for (mode, listed, constant, expected) in [
            (Everywhere, false, Some(true), [true, true, true]),
            (Everywhere, true, Some(true), [true, true, true]),
            (Only, false, Some(false), [false, false, false]),
            (Only, true, None, [true, false, false]),
            (Except, false, Some(true), [true, true, true]),
            (Except, true, None, [false, true, false]),
        ] {
            let mut rule = AppFilter {
                mode,
                ..Default::default()
            };
            if listed {
                assert!(rule.add("Übung.exe").unwrap());
                assert!(!rule.add("übung.EXE").unwrap());
            }
            assert_eq!(rule.constant_visibility(), constant);
            assert_eq!(
                [Some("ÜBUNG.EXE"), Some("übung2.exe"), None].map(|exe| rule.allows(exe)),
                expected
            );
        }
        assert_ne!(
            compare_executables("Straße.exe", "Strasse.exe"),
            Ordering::Equal
        );
    }

    #[test]
    fn settings_load_legacy_defaults_and_validate_imported_rules() {
        let old = serde_json::to_value(Settings::default()).unwrap();
        assert!(old.get("app_filter").is_none());
        let restored: Settings = serde_json::from_value(old).unwrap();
        assert_eq!(restored.app_filter, AppFilter::default());
        let mut state = AppState::default();
        state.settings.app_filter.add("Game.exe").unwrap();
        let encoded = serde_json::to_value(&state.settings).unwrap();
        assert_eq!(
            serde_json::from_value::<Settings>(encoded).unwrap(),
            state.settings
        );
        for invalid in [
            r"C:\Games\game.exe",
            "game?.exe",
            ".exe",
            "CON.log.exe",
            "LPT².exe",
            "game.dll",
            "GAME.EXE",
        ] {
            state.settings.app_filter.apps.push(invalid.into());
            assert!(validate_state(&state).is_err(), "{invalid}");
            state.settings.app_filter.apps.pop();
        }
        assert!(validate_executable(&format!("{}.exe", "💿".repeat(126))).is_err());
        state.settings.app_filter.apps = (0..256).map(|id| format!("game{id}.exe")).collect();
        assert!(validate_state(&state).is_ok());
        assert!(state.settings.app_filter.add("extra.exe").is_err());
        state.settings.app_filter.apps.push("extra.exe".into());
        assert!(validate_state(&state).is_err());
    }
}
