use std::{
    mem::size_of,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::PathBuf,
};

use anyhow::{Context, Result, ensure};
use windows::{
    Win32::{
        Foundation::{
            APPMODEL_ERROR_NO_PACKAGE, ERROR_INSUFFICIENT_BUFFER, HANDLE, HLOCAL, LocalFree,
        },
        Security::{
            Authorization::ConvertSidToStringSidW, GetTokenInformation, PSID, TOKEN_GROUPS,
            TOKEN_INFORMATION_CLASS, TOKEN_QUERY, TOKEN_USER, TokenLogonSid, TokenUser,
        },
        Storage::Packaging::Appx::GetPackageFullName,
        System::{
            RemoteDesktop::ProcessIdToSessionId,
            Threading::{
                GetCurrentProcess, GetCurrentProcessId, GetProcessId, OpenProcess,
                OpenProcessToken, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
        },
    },
    core::{PCWSTR, PWSTR},
};

#[derive(Clone, Debug)]
pub struct Identity {
    pub user_sid: String,
    pub logon_sid: String,
    pub session: u32,
    pub package: Option<String>,
    pub image: PathBuf,
}

impl Identity {
    pub fn from_handle(process: HANDLE) -> Result<Self> {
        let pid = unsafe { GetProcessId(process) };
        ensure!(pid != 0, "Process handle is unavailable");
        unsafe { Self::from_process(process, pid) }
    }

    pub fn current() -> Result<Self> {
        unsafe { Self::from_process(GetCurrentProcess(), GetCurrentProcessId()) }
    }

    pub fn process(pid: u32) -> Result<Self> {
        unsafe {
            let process = owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?);
            Self::from_process(raw(&process), pid)
        }
    }

    unsafe fn from_process(process: HANDLE, pid: u32) -> Result<Self> {
        unsafe {
            let mut token = HANDLE::default();
            OpenProcessToken(process, TOKEN_QUERY, &mut token)?;
            let token = owned(token);
            let user = token_information(raw(&token), TokenUser)?;
            let user = &*user.as_ptr().cast::<TOKEN_USER>();
            let user_sid = sid_string(user.User.Sid)?;
            let groups = token_information(raw(&token), TokenLogonSid)?;
            let groups = &*groups.as_ptr().cast::<TOKEN_GROUPS>();
            ensure!(groups.GroupCount == 1, "Process has no unique logon SID");
            let logon_sid = sid_string(groups.Groups[0].Sid)?;
            let mut session = 0;
            ProcessIdToSessionId(pid, &mut session)?;
            let image = process_image_path(process)?.canonicalize()?;
            let package = package_name(process)?;
            Ok(Self {
                user_sid,
                logon_sid,
                session,
                package,
                image,
            })
        }
    }

    pub fn verify_peer(&self, peer: &Self, allowed_files: &[&str]) -> Result<()> {
        self.verify_peer_at(
            peer,
            allowed_files,
            self.package.as_deref(),
            self.image.parent(),
        )
    }

    pub(crate) fn verify_peer_at(
        &self,
        peer: &Self,
        allowed_files: &[&str],
        package: Option<&str>,
        directory: Option<&std::path::Path>,
    ) -> Result<()> {
        ensure!(
            peer.user_sid == self.user_sid
                && peer.logon_sid == self.logon_sid
                && peer.session == self.session,
            "IPC peer belongs to another user or logon session"
        );
        ensure!(
            peer.package.as_deref() == package,
            "IPC peer package version does not match"
        );
        let name = peer
            .image
            .file_name()
            .and_then(|name| name.to_str())
            .context("IPC peer has no executable name")?;
        ensure!(
            allowed_files
                .iter()
                .any(|allowed| name.eq_ignore_ascii_case(allowed)),
            "Unexpected IPC executable"
        );
        ensure!(
            peer.image.parent() == directory,
            "IPC executable is outside the application directory"
        );
        Ok(())
    }
}

pub fn instance_scope(scope: &str) -> Result<String> {
    let installation = crate::desktop::current_installation()?;
    let channel = installation.as_ref().map(|app| app.channel.name());
    qualified_scope(scope, channel)
}

fn qualified_scope(scope: &str, family: Option<&str>) -> Result<String> {
    ensure!(
        !scope.is_empty()
            && scope.len() <= 64
            && scope
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-'),
        "Invalid IPC scope"
    );
    Ok(match family {
        Some(family) => format!("{scope}.{family}"),
        None => scope.to_owned(),
    })
}

pub fn control_pipe_name(scope: &str) -> Result<String> {
    let scope = instance_scope(scope)?;
    let mut session = 0;
    unsafe {
        ProcessIdToSessionId(GetCurrentProcessId(), &mut session)?;
    }
    Ok(format!(
        r"\\.\pipe\LOCAL\crosshair-rs.control.v1.{session}.{scope}"
    ))
}

pub fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}
pub fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

pub(crate) fn process_image_path(process: HANDLE) -> Result<PathBuf> {
    let mut buffer = vec![0; 260];
    loop {
        let mut length = buffer.len() as u32;
        let result = unsafe {
            QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(buffer.as_mut_ptr()),
                &mut length,
            )
        };
        match result {
            Ok(()) => {
                return Ok(PathBuf::from(String::from_utf16(
                    &buffer[..length as usize],
                )?));
            }
            Err(error)
                if error.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult()
                    && buffer.len() < 32_768 =>
            {
                buffer.resize(32_768, 0);
            }
            Err(error) => return Err(error.into()),
        }
    }
}

/// # Safety
/// Transfer one valid owned Windows handle, never a pseudo handle or a borrowed handle.
pub unsafe fn owned(handle: HANDLE) -> OwnedHandle {
    unsafe { OwnedHandle::from_raw_handle(handle.0) }
}

unsafe fn token_information(token: HANDLE, kind: TOKEN_INFORMATION_CLASS) -> Result<Vec<usize>> {
    unsafe {
        let mut bytes = 0;
        let _ = GetTokenInformation(token, kind, None, 0, &mut bytes);
        ensure!(
            bytes > 0 && bytes <= 64 * 1024,
            "Invalid process token information size"
        );
        let mut buffer = vec![0usize; (bytes as usize).div_ceil(size_of::<usize>())];
        GetTokenInformation(
            token,
            kind,
            Some(buffer.as_mut_ptr().cast()),
            bytes,
            &mut bytes,
        )?;
        Ok(buffer)
    }
}

pub(crate) unsafe fn sid_string(sid: PSID) -> Result<String> {
    unsafe {
        let mut value = PWSTR::null();
        ConvertSidToStringSidW(sid, &mut value)?;
        let result = value.to_string();
        LocalFree(Some(HLOCAL(value.0.cast())));
        Ok(result?)
    }
}

unsafe fn package_name(process: HANDLE) -> Result<Option<String>> {
    unsafe {
        let mut length = 0;
        let result = GetPackageFullName(process, &mut length, None);
        if result == APPMODEL_ERROR_NO_PACKAGE {
            return Ok(None);
        }
        ensure!(
            result == ERROR_INSUFFICIENT_BUFFER && (1..=1024).contains(&length),
            "Could not inspect package identity"
        );
        let mut buffer = vec![0; length as usize];
        let result = GetPackageFullName(process, &mut length, Some(PWSTR(buffer.as_mut_ptr())));
        result.ok()?;
        Ok(Some(PCWSTR(buffer.as_ptr()).to_string()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_channels_and_source_builds_can_run_side_by_side() -> Result<()> {
        let stable = qualified_scope("app", Some("Crosshair.Example_publisher"))?;
        let preview = qualified_scope("app", Some("Crosshair.Example.Preview_publisher"))?;
        assert_ne!(stable, preview);
        assert_ne!(stable, qualified_scope("app", None)?);
        assert_eq!(qualified_scope("app", None)?, "app");
        assert!(qualified_scope("app.Crosshair.Example_publisher", None).is_err());
        Ok(())
    }

    #[test]
    fn widget_peers_must_match_the_registered_package_path_and_logon() -> Result<()> {
        let own = Identity::current()?;
        let directory = own.image.with_file_name("registered-widget");
        let mut peer = own.clone();
        peer.image = directory.join("crosshair-gamebar.exe");
        peer.package = Some("widget_1_x64".into());
        let check = |identity: &Identity| {
            own.verify_peer_at(
                identity,
                &["crosshair-gamebar.exe"],
                Some("widget_1_x64"),
                Some(&directory),
            )
        };
        check(&peer)?;
        peer.session += 1;
        assert!(check(&peer).is_err());
        peer.session = own.session;
        peer.package = Some("widget_2_x64".into());
        assert!(check(&peer).is_err());
        peer.package = Some("widget_1_x64".into());
        peer.image = directory.join("other").join("crosshair-gamebar.exe");
        assert!(check(&peer).is_err());
        Ok(())
    }

    #[test]
    fn rejects_other_session_package_and_executable() -> Result<()> {
        let own = Identity::current()?;
        let name = own.image.file_name().unwrap().to_str().unwrap();
        own.verify_peer(&own, &[name])?;
        let mut peer = own.clone();
        peer.session += 1;
        assert!(own.verify_peer(&peer, &[name]).is_err());
        peer = own.clone();
        peer.package = Some("different_package".into());
        assert!(own.verify_peer(&peer, &[name]).is_err());
        assert!(own.verify_peer(&own, &["another.exe"]).is_err());
        assert!(control_pipe_name("../escape").is_err());
        Ok(())
    }
}
