use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Component, Path, PathBuf, Prefix},
};

use anyhow::{Context, Result, bail, ensure};
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, HANDLE},
        Globalization::{CSTR_EQUAL, CompareStringOrdinal},
        Security::{
            GetTokenInformation, TOKEN_ELEVATION, TOKEN_ELEVATION_TYPE, TOKEN_QUERY,
            TokenElevation, TokenElevationType, TokenElevationTypeDefault,
        },
        System::{
            Com::CoTaskMemFree,
            Registry::*,
            RemoteDesktop::ProcessIdToSessionId,
            Threading::{GetCurrentProcess, GetCurrentProcessId, OpenProcessToken},
        },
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

    pub fn installation(self) -> Result<Option<Installation>> {
        self.find_installation(None)
    }

    fn find_installation(self, image: Option<&Path>) -> Result<Option<Installation>> {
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
            // Don't follow user-controlled paths across a UAC elevation boundary.
            if hive == HKEY_CURRENT_USER && !can_use_user_installation()? {
                if image.is_some_and(|image| !names_image_directory(&directory, image)) {
                    return Ok(None);
                }
                bail!(
                    "Open the per-user installation of crosshair-rs without administrator privileges"
                );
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
            if image.is_some_and(|image| !app.contains(image)) {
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
    let parent = HSTRING::from(parent.strip_prefix(r"\\?\").unwrap_or(parent));
    let directory = HSTRING::from(directory.trim_end_matches(['\\', '/']).replace('/', "\\"));
    unsafe { CompareStringOrdinal(&directory, &parent, true) == CSTR_EQUAL }
}

// With UAC disabled, an administrator's normal desktop token is already elevated.
// Keep explicitly elevated processes and services out of per-user installations.
fn natural_desktop_admin(kind: TOKEN_ELEVATION_TYPE, session: u32) -> bool {
    kind == TokenElevationTypeDefault && session != 0
}

fn can_use_user_installation() -> Result<bool> {
    let mut token = Owned::<HANDLE>::default();
    let mut elevation = TOKEN_ELEVATION::default();
    let mut size = 0;
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut *token)?;
        GetTokenInformation(
            *token,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        )?;
        if elevation.TokenIsElevated == 0 {
            return Ok(true);
        }
        let mut kind = TOKEN_ELEVATION_TYPE::default();
        GetTokenInformation(
            *token,
            TokenElevationType,
            Some((&raw mut kind).cast()),
            size_of::<TOKEN_ELEVATION_TYPE>() as u32,
            &mut size,
        )?;
        let mut session = 0;
        ProcessIdToSessionId(GetCurrentProcessId(), &mut session)?;
        Ok(natural_desktop_admin(kind, session))
    }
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
        if let Some(installation) = channel.find_installation(Some(&image))? {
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
    use windows::Win32::Security::{TokenElevationTypeFull, TokenElevationTypeLimited};

    #[test]
    fn elevated_user_installations_require_an_unsplit_desktop_token() {
        assert!(natural_desktop_admin(TokenElevationTypeDefault, 1));
        assert!(!natural_desktop_admin(TokenElevationTypeDefault, 0));
        assert!(!natural_desktop_admin(TokenElevationTypeFull, 1));
        assert!(!natural_desktop_admin(TokenElevationTypeLimited, 1));
    }

    #[test]
    fn elevated_lookup_matches_the_image_without_opening_the_registered_directory() {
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
