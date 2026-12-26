use crate::identity::{owned, raw, sid_string};
use anyhow::{Result, ensure};
use windows::Win32::{
    Foundation::{HLOCAL, LocalFree},
    Security::{
        ACL,
        Authorization::{
            EXPLICIT_ACCESS_W, GRANT_ACCESS, GetSecurityInfo, SE_KERNEL_OBJECT, SetEntriesInAclW,
            SetSecurityInfo, TRUSTEE_IS_SID, TRUSTEE_IS_UNKNOWN, TRUSTEE_W,
        },
        DACL_SECURITY_INFORMATION, FreeSid,
        Isolation::DeriveAppContainerSidFromAppContainerName,
        NO_INHERITANCE, PSECURITY_DESCRIPTOR, PSID, TOKEN_ACCESS_MASK, TOKEN_QUERY,
    },
    Storage::FileSystem::{READ_CONTROL, WRITE_DAC},
    System::Threading::{GetCurrentProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION},
};

pub(super) fn prepare_access(family: &str) -> Result<String> {
    unsafe {
        // Windows derives a package's AppContainer SID from its family name.
        let sid = DeriveAppContainerSidFromAppContainerName(&windows::core::HSTRING::from(family))?;
        ensure!(
            !sid.is_invalid(),
            "The Game Bar widget has no AppContainer SID"
        );
        let result = sid_string(sid).and_then(|value| {
            allow_widget_queries(sid)?;
            Ok(value)
        });
        FreeSid(sid);
        result
    }
}

fn allow_widget_queries(sid: PSID) -> Result<()> {
    unsafe {
        let grant = |handle, access| -> Result<()> {
            let mut old = std::ptr::null_mut::<ACL>();
            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            GetSecurityInfo(
                handle,
                SE_KERNEL_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(&mut old),
                None,
                Some(&mut descriptor),
            )
            .ok()?;
            let entry = EXPLICIT_ACCESS_W {
                grfAccessPermissions: access,
                grfAccessMode: GRANT_ACCESS,
                grfInheritance: NO_INHERITANCE,
                Trustee: TRUSTEE_W {
                    TrusteeForm: TRUSTEE_IS_SID,
                    TrusteeType: TRUSTEE_IS_UNKNOWN,
                    ptstrName: windows::core::PWSTR(sid.0.cast()),
                    ..Default::default()
                },
            };
            let mut updated = std::ptr::null_mut();
            let merged = SetEntriesInAclW(Some(&[entry]), Some(old), &mut updated).ok();
            let result = merged.and_then(|_| {
                SetSecurityInfo(
                    handle,
                    SE_KERNEL_OBJECT,
                    DACL_SECURITY_INFORMATION,
                    None,
                    None,
                    Some(updated),
                    None,
                )
                .ok()
            });
            let _ = LocalFree(Some(HLOCAL(descriptor.0)));
            if !updated.is_null() {
                let _ = LocalFree(Some(HLOCAL(updated.cast())));
            }
            result.map_err(Into::into)
        };
        grant(GetCurrentProcess(), PROCESS_QUERY_LIMITED_INFORMATION.0)?;
        let mut token = Default::default();
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ACCESS_MASK(TOKEN_QUERY.0 | WRITE_DAC.0 | READ_CONTROL.0),
            &mut token,
        )?;
        let token = owned(token);
        grant(raw(&token), TOKEN_QUERY.0)
    }
}
