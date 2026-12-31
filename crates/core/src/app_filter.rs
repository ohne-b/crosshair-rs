use std::{cmp::Ordering, path::Path};

use serde::{Deserialize, Serialize};

use crate::{Id, Settings, ValidationError};

const MAX_APPS: usize = 256;

/// Transient focus information. Only the filename or app ID can become a rule.
#[derive(PartialEq, Eq)]
pub struct ForegroundApp {
    pub name: String,
    pub is_game: bool,
}

impl ForegroundApp {
    pub fn from_windows_path(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_str()?;
        let folders: Vec<_> = path.parent()?.iter().collect();
        let is_game = name.to_ascii_lowercase().ends_with("-win64-shipping.exe")
            || folders.windows(3).any(|dirs| {
                (dirs[0].eq_ignore_ascii_case("steamapps")
                    && dirs[1].eq_ignore_ascii_case("common"))
                    || (dirs[0].eq_ignore_ascii_case("XboxGames")
                        && dirs[2].eq_ignore_ascii_case("Content"))
            });
        Some(Self {
            name: name.to_owned(),
            is_game,
        })
    }

    pub fn from_linux_id(name: String) -> Self {
        let is_game = name
            .strip_prefix("linux:steam_app_")
            .is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()));
        Self { name, is_game }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppProfile {
    pub app: String,
    pub profile: Id,
}

impl Settings {
    pub fn needs_foreground(&self) -> bool {
        self.app_filter.constant_visibility().is_none()
            || self
                .app_profiles
                .iter()
                .any(|rule| rule.app.starts_with("linux:") == cfg!(target_os = "linux"))
    }

    pub fn assigned_profile(&self, app: &str) -> Option<Id> {
        self.app_profiles
            .iter()
            .find(|rule| compare_executables(&rule.app, app).is_eq())
            .map(|rule| rule.profile)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppFilterMode {
    #[default]
    Everywhere,
    Games,
    Only,
    Except,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameException {
    pub app: String,
    pub include: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppFilter {
    pub mode: AppFilterMode,
    pub apps: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exceptions: Vec<GameException>,
}

impl AppFilter {
    pub(crate) fn is_default(&self) -> bool {
        self.mode == AppFilterMode::Everywhere && self.apps.is_empty() && self.exceptions.is_empty()
    }

    pub fn constant_visibility(&self) -> Option<bool> {
        match self.mode {
            AppFilterMode::Everywhere => Some(true),
            AppFilterMode::Only if self.apps.is_empty() => Some(false),
            AppFilterMode::Except if self.apps.is_empty() => Some(true),
            _ => None,
        }
    }

    pub fn allows(&self, foreground: Option<&ForegroundApp>) -> bool {
        if let Some(visible) = self.constant_visibility() {
            return visible;
        }
        let Some(app) = foreground else { return false };
        if self.mode == AppFilterMode::Games {
            return self.exception(&app.name).unwrap_or(app.is_game);
        }
        self.contains(&app.name) == (self.mode == AppFilterMode::Only)
    }

    fn exception(&self, executable: &str) -> Option<bool> {
        self.exceptions
            .iter()
            .find(|rule| compare_executables(&rule.app, executable).is_eq())
            .map(|rule| rule.include)
    }

    pub fn contains(&self, executable: &str) -> bool {
        if self.mode == AppFilterMode::Games {
            return self.exception(executable).is_some();
        }
        self.apps
            .iter()
            .any(|app| compare_executables(app, executable).is_eq())
    }

    pub fn add(&mut self, executable: &str) -> Result<bool, ValidationError> {
        validate_executable(executable)?;
        if self.contains(executable) {
            return Ok(false);
        }
        if self.mode == AppFilterMode::Games {
            check_count(self.exceptions.len() + 1)?;
            self.exceptions.push(GameException {
                app: executable.to_owned(),
                include: true,
            });
        } else {
            check_count(self.apps.len() + 1)?;
            self.apps.push(executable.to_owned());
        }
        Ok(true)
    }

    pub(crate) fn validate(&self) -> Result<(), ValidationError> {
        validate_apps(self.apps.iter().map(String::as_str))?;
        validate_apps(self.exceptions.iter().map(|rule| rule.app.as_str()))
    }
}

pub(crate) fn validate_apps<'a>(
    apps: impl ExactSizeIterator<Item = &'a str>,
) -> Result<(), ValidationError> {
    check_count(apps.len())?;
    let mut names = Vec::with_capacity(apps.len());
    for app in apps {
        validate_executable(app)?;
        names.push(app);
    }
    names.sort_unstable_by(|a, b| compare_executables(a, b));
    if names
        .windows(2)
        .any(|pair| compare_executables(pair[0], pair[1]).is_eq())
    {
        return Err(ValidationError::new("apps", "duplicate app"));
    }
    Ok(())
}

fn check_count(count: usize) -> Result<(), ValidationError> {
    if count > MAX_APPS {
        return Err(ValidationError::new("apps", "at most 256 apps"));
    }
    Ok(())
}

pub fn compare_executables(left: &str, right: &str) -> Ordering {
    match (left.strip_prefix("linux:"), right.strip_prefix("linux:")) {
        (Some(a), Some(b)) => return a.cmp(b),
        (Some(_), None) => return Ordering::Greater,
        (None, Some(_)) => return Ordering::Less,
        _ => {}
    }
    #[cfg(windows)]
    if !left.is_ascii() || !right.is_ascii() {
        return compare_unicode_names(left, right);
    }
    // Portable readers preserve non-ASCII bytes so validation accepts distinct Windows names.
    left.bytes()
        .map(|b| b.to_ascii_uppercase())
        .cmp(right.bytes().map(|b| b.to_ascii_uppercase()))
}

#[cfg(windows)]
fn compare_unicode_names(left: &str, right: &str) -> Ordering {
    use windows::Win32::Globalization::{
        CSTR_EQUAL, CSTR_GREATER_THAN, CSTR_LESS_THAN, CompareStringOrdinal,
    };

    let left: Vec<_> = left.encode_utf16().collect();
    let right: Vec<_> = right.encode_utf16().collect();
    // Both slices stay alive for the call and supply their own UTF-16 lengths.
    #[expect(unsafe_code)]
    let order = unsafe { CompareStringOrdinal(&left, &right, true) };
    match order {
        CSTR_LESS_THAN => Ordering::Less,
        CSTR_EQUAL => Ordering::Equal,
        CSTR_GREATER_THAN => Ordering::Greater,
        _ => left.cmp(&right),
    }
}

pub fn validate_executable(name: &str) -> Result<(), ValidationError> {
    if let Some(id) = name.strip_prefix("linux:") {
        if id.is_empty()
            || id.trim() != id
            || id.len() > 255
            || id.contains(['/', '\\'])
            || id.chars().any(char::is_control)
        {
            return Err(ValidationError::new("apps", "invalid Linux app ID"));
        }
        return Ok(());
    }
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
            "apps",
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

    fn app(name: &str) -> ForegroundApp {
        ForegroundApp {
            name: name.into(),
            is_game: false,
        }
    }

    #[test]
    fn game_detection_matches_install_layouts_and_specific_identifiers() {
        for (path, expected) in [
            ("D:/Library/SteamApps/COMMON/Example/bin/Game.exe", true),
            ("D:/xboxgames/Example/CONTENT/Game.exe", true),
            ("D:/Games/Example-Win64-Shipping.EXE", true),
            ("D:/Library/steamapps/common/Tool.exe", false),
            ("D:/notsteamapps/common/Example/Game.exe", false),
            ("D:/XboxGames/Example/Tools/Game.exe", false),
            ("D:/Games/Example-Win64-Shipping.exe.bak", false),
            ("D:/Games/Game.exe", false),
        ] {
            let app = ForegroundApp::from_windows_path(Path::new(path)).unwrap();
            assert_eq!(app.is_game, expected, "{path}");
            assert!(!app.name.contains('/'));
        }
        for (id, expected) in [
            ("linux:steam_app_123", true),
            ("linux:steam_app_", false),
            ("linux:steam_app_+123", false),
            ("linux:steam_app_123_helper", false),
            ("linux:Steam_app_123", false),
            ("linux:org.example.Game", false),
        ] {
            assert_eq!(
                ForegroundApp::from_linux_id(id.into()).is_game,
                expected,
                "{id}"
            );
        }
    }

    #[test]
    fn game_exceptions_override_detection_and_survive_mode_changes() {
        let mut settings = Settings::default();
        settings.app_filter.mode = Games;
        assert!(settings.needs_foreground());
        let filter = &mut settings.app_filter;
        let steam = ForegroundApp::from_linux_id("linux:steam_app_123".into());
        let other = app("game.exe");
        assert!(!filter.allows(None));
        assert!(filter.allows(Some(&steam)));
        assert!(!filter.allows(Some(&other)));
        assert!(filter.add(&steam.name).unwrap());
        filter.exceptions[0].include = false;
        assert!(filter.add("Game.exe").unwrap());
        assert!(!filter.add(&other.name).unwrap());
        assert!(!filter.allows(Some(&steam)));
        assert!(filter.allows(Some(&other)));

        filter.mode = Only;
        assert!(filter.add(&steam.name).unwrap());
        assert!(filter.allows(Some(&steam)));
        assert!(!filter.allows(Some(&other)));
        filter.mode = Everywhere;
        filter.apps.clear();
        let restored: Settings =
            serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
        assert_eq!(restored, settings);
        assert!(!restored.needs_foreground());
        for invalid in ["GAME.EXE", "linux:steam_app_123", "path/game.exe"] {
            let mut bad = restored.app_filter.clone();
            bad.exceptions.push(GameException {
                app: invalid.into(),
                include: true,
            });
            assert!(bad.validate().is_err());
        }
    }

    #[test]
    fn linux_ids_are_distinct_from_windows_names_and_round_trip() {
        let mut rule = AppFilter {
            mode: AppFilterMode::Only,
            ..Default::default()
        };
        for name in [
            "Game.exe",
            "linux:Game.exe",
            "linux:game.exe",
            "linux:org.game.App",
        ] {
            assert!(rule.add(name).unwrap());
        }
        assert!(!rule.allows(Some(&app("linux:GAME.exe"))));
        assert!(rule.allows(Some(&app("GAME.EXE"))));
        assert!(!rule.allows(None));
        for bad in ["linux:", "linux:/path", "linux: id", "linux:a\nb"] {
            assert!(rule.add(bad).is_err());
        }
        let restored: AppFilter =
            serde_json::from_slice(&serde_json::to_vec(&rule).unwrap()).unwrap();
        restored.validate().unwrap();
        assert_eq!(restored, rule);
    }

    #[test]
    fn profile_assignments_use_the_same_app_identity_rules_as_visibility() {
        let mut state = AppState::default();
        assert!(!state.settings.needs_foreground());
        let profile = state.active_profile;
        for app in ["Game.exe", "linux:Game.exe"] {
            state.settings.app_profiles.push(AppProfile {
                app: app.into(),
                profile,
            });
            if app == "Game.exe" {
                assert_eq!(
                    state.settings.needs_foreground(),
                    !cfg!(target_os = "linux")
                );
            }
        }
        validate_state(&state).unwrap();
        assert!(state.settings.needs_foreground());
        assert_eq!(state.settings.assigned_profile("GAME.EXE"), Some(profile));
        assert_eq!(
            state.settings.assigned_profile("linux:Game.exe"),
            Some(profile)
        );
        assert_eq!(state.settings.assigned_profile("linux:game.exe"), None);

        for app in ["game.exe", "linux:Game.exe", "path/game.exe"] {
            state.settings.app_profiles.push(AppProfile {
                app: app.into(),
                profile,
            });
            assert!(validate_state(&state).is_err());
            state.settings.app_profiles.pop();
        }
        state.settings.app_profiles[0].profile = Id::nil();
        assert!(validate_state(&state).is_err());
    }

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
                assert!(rule.add("Game.exe").unwrap());
                assert!(!rule.add("GAME.EXE").unwrap());
            }
            assert_eq!(rule.constant_visibility(), constant);
            assert_eq!(
                [Some(&app("GAME.EXE")), Some(&app("game2.exe")), None].map(|exe| rule.allows(exe)),
                expected
            );
        }
    }

    #[test]
    fn settings_load_legacy_defaults_and_validate_imported_rules() {
        let old = serde_json::to_value(Settings::default()).unwrap();
        assert!(old.get("app_filter").is_none());
        assert!(old.get("app_profiles").is_none());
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

    #[cfg(windows)]
    #[test]
    fn windows_ordinal_names_match_the_same_way_when_added_or_imported() {
        for (first, second, equal) in [
            ("ᾀ.exe", "ᾈ.exe", true),
            ("µ.exe", "Μ.exe", false),
            ("Straße.exe", "Strasse.exe", false),
        ] {
            let mut rule = AppFilter {
                mode: Only,
                ..Default::default()
            };
            rule.add(first).unwrap();
            assert_eq!(rule.allows(Some(&app(second))), equal);
            assert_eq!(rule.add(second).unwrap(), !equal);
            rule.apps = vec![first.into(), second.into()];
            assert_eq!(rule.validate().is_err(), equal);
        }
        assert!(compare_executables("a.exe", "[.exe").is_lt());
        assert!(compare_executables("", "Ü.exe").is_lt());
    }
}
