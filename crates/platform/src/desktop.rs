use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Component, Path, PathBuf, Prefix},
};

use anyhow::{Context, Result, ensure};
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND},
        Globalization::{CSTR_EQUAL, CompareStringOrdinal},
        Storage::FileSystem::GetShortPathNameW,
        System::{Com::CoTaskMemFree, Registry::*},
        UI::Shell::{FOLDERID_LocalAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
    },
    core::{HSTRING, Owned},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Stable,
    Preview,
}

#[derive(Debug)]
pub struct Installation {
    pub channel: Channel,
    pub directory: PathBuf,
    pub version: String,
}

pub fn local_app_data() -> Result<PathBuf> {
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_LocalAppData, KF_FLAG_DEFAULT, None)
            .context("Windows local app data is unavailable")?;
        let folder = OsString::from_wide(path.as_wide());
        CoTaskMemFree(Some(path.0.cast()));
        Ok(PathBuf::from(folder))
    }
}

impl Channel {
    pub fn name(self) -> &'static str {
        match self {
            Self::Stable => "crosshair-rs",
            Self::Preview => "crosshair-rs.Preview",
        }
    }

    pub fn widget_family(self) -> &'static str {
        match self {
            Self::Stable => "OhneB.crosshair-rs.GameBar_0c0cqzve6jhp6",
            Self::Preview => "OhneB.crosshair-rs.GameBar.Preview_0c0cqzve6jhp6",
        }
    }

    pub fn data_folder(self) -> &'static str {
        match self {
            Self::Stable => "Desktop",
            Self::Preview => "Desktop.Preview",
        }
    }

    pub fn installation_for(self, image: &Path) -> Result<Option<Installation>> {
        let key = HSTRING::from(format!(
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{}",
            self.name()
        ));
        for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            let mut registration = Owned::<HKEY>::default();
            let status = unsafe {
                RegOpenKeyExW(
                    hive,
                    &key,
                    None,
                    KEY_QUERY_VALUE | KEY_WOW64_64KEY,
                    &mut *registration,
                )
            };
            if status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND {
                continue;
            }
            status.ok()?;
            let directory = registry_string(*registration, "", "InstallLocation")?
                .context("The installed application directory is missing")?;
            // Match the running copy before opening a path from the user registry.
            if hive == HKEY_CURRENT_USER && !names_image_directory(&directory, image) {
                return Ok(None);
            }
            let directory = PathBuf::from(directory);
            ensure!(
                directory.has_root()
                    && matches!(directory.components().next(),
                    Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_))),
                "The installed application directory is invalid"
            );
            let version = registry_string(*registration, "", "DisplayVersion")?
                .context("The installed application version is missing")?;
            let app = Installation {
                channel: self,
                directory,
                version,
            };
            if !app.contains(image) {
                return Ok(None);
            }
            return Ok(Some(app));
        }
        Ok(None)
    }
}

fn names_image_directory(directory: &str, image: &Path) -> bool {
    let Some(parent) = image.parent().and_then(Path::to_str) else {
        return false;
    };
    let registered = directory.trim_end_matches(['\\', '/']).replace('/', "\\");
    let long = parent.strip_prefix(r"\\?\").unwrap_or(parent);
    if equal_path(&registered, long) {
        return true;
    }

    // Ask Windows for aliases of the trusted image, never an unrelated registry path.
    let mut buffer = vec![0u16; 32768];
    let len = unsafe { GetShortPathNameW(&HSTRING::from(parent), Some(&mut buffer)) } as usize;
    if len == 0 || len >= buffer.len() {
        return false;
    }
    let short = String::from_utf16_lossy(&buffer[..len]);
    matches_spelling(
        &registered,
        long,
        short.strip_prefix(r"\\?\").unwrap_or(&short),
    )
}

fn equal_path(a: &str, b: &str) -> bool {
    unsafe { CompareStringOrdinal(&HSTRING::from(a), &HSTRING::from(b), true) == CSTR_EQUAL }
}

fn matches_spelling(registered: &str, long: &str, short: &str) -> bool {
    let mut names = long.split('\\').zip(short.split('\\'));
    registered.split('\\').all(|part| {
        names
            .next()
            .is_some_and(|(long, short)| equal_path(part, long) || equal_path(part, short))
    }) && names.next().is_none()
}

impl Installation {
    fn contains(&self, image: &Path) -> bool {
        let Some(parent) = image.parent() else {
            return false;
        };
        matches!(
            image.file_name().and_then(|name| name.to_str()),
            Some("crosshair-engine.exe" | "crosshair-editor.exe")
        ) && self
            .directory
            .canonicalize()
            .is_ok_and(|directory| parent == directory)
    }
}

pub fn current_installation() -> Result<Option<Installation>> {
    let image = std::env::current_exe()?.canonicalize()?;
    for channel in [Channel::Stable, Channel::Preview] {
        if let Some(installation) = channel.installation_for(&image)? {
            return Ok(Some(installation));
        }
    }
    Ok(None)
}

pub fn registry_string(hive: HKEY, key: &str, name: &str) -> Result<Option<String>> {
    let mut data = vec![0u16; 32_768];
    let mut bytes = (data.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            hive,
            &HSTRING::from(key),
            &HSTRING::from(name),
            RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND {
        return Ok(None);
    }
    status.ok()?;
    ensure!(
        bytes >= 2 && bytes.is_multiple_of(2),
        "Invalid Windows registry string"
    );
    let value = String::from_utf16(&data[..bytes as usize / 2 - 1])?;
    ensure!(!value.contains('\0'), "Invalid Windows registry string");
    Ok(Some(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_names_only_match_the_corresponding_folder() {
        let long = r"C:\Program Files\Crosshair Editor";
        let short = r"C:\PROGRA~1\CROSSH~1";
        assert!(matches_spelling(
            r"c:\progra~1\Crosshair Editor",
            long,
            short
        ));
        assert!(matches_spelling(short, long, short));
        assert!(!matches_spelling(r"C:\PROGRA~2\CROSSH~1", long, short));
        assert!(!matches_spelling(r"C:\PROGRA~1", long, short));
        assert!(!matches_spelling(
            r"C:\PROGRA~1\CROSSH~1\Other",
            long,
            short
        ));
    }

    #[test]
    fn personal_lookup_matches_the_image_without_opening_the_registered_directory() {
        let image = Path::new(r"\\?\C:\Apps\Crosshair\crosshair-engine.exe");
        assert!(names_image_directory(r"c:\apps\crosshair\", image));
        assert!(!names_image_directory(r"C:\Apps\Other", image));
        assert!(!names_image_directory(
            r"\\example.invalid\Apps\Crosshair",
            image
        ));
    }

    #[test]
    fn only_the_desktop_executables_in_the_registered_directory_match() -> Result<()> {
        let root = std::env::current_dir()?.canonicalize()?;
        let app = Installation {
            channel: Channel::Stable,
            directory: root.clone(),
            version: "1.0.0".into(),
        };
        assert!(app.contains(&root.join("crosshair-editor.exe")));
        assert!(app.contains(&root.join("crosshair-engine.exe")));
        assert!(!app.contains(&root.join("source").join("crosshair-engine.exe")));
        assert!(!app.contains(&root.join("desktop-user.exe")));
        assert_ne!(
            Channel::Preview.widget_family(),
            Channel::Stable.widget_family()
        );
        assert_ne!(
            Channel::Preview.data_folder(),
            Channel::Stable.data_folder()
        );
        Ok(())
    }
}
