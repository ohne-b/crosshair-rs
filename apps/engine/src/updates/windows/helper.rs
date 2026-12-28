use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    mem::size_of,
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use anyhow::{Context, Result, ensure};
use crosshair_core::Id;
use crosshair_platform::desktop::{Channel, Installation};
use crosshair_platform::identity::{Identity, owned, raw, wide};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use windows::{
    Win32::{
        Foundation::*,
        Security::{Authorization::*, *},
        Storage::FileSystem::*,
        System::{Diagnostics::ToolHelp::*, LibraryLoader::SetDllDirectoryW, Threading::*},
    },
    core::{PCWSTR, PWSTR},
};

use super::{
    Ready, RestartIntent,
    manifest::{self, Manifest},
    package,
};

// WinBase.h constants not included in the Win32 metadata projection.
const PROCESS_CREATION_MITIGATION_POLICY_IMAGE_LOAD_PREFER_SYSTEM32_ALWAYS_ON: u64 =
    0x1000_0000_0000_0000;
const PROCESS_CREATION_MITIGATION_POLICY_BLOCK_NON_MICROSOFT_BINARIES_ALWAYS_ON: u64 =
    0x0000_1000_0000_0000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SetupResult {
    Complete,
    RebootRequired,
}

impl SetupResult {
    fn from_code(code: Option<i32>) -> Result<Self> {
        match code {
            Some(0) => Ok(Self::Complete),
            Some(3010 | 1641) => Ok(Self::RebootRequired),
            Some(code) => anyhow::bail!("Setup was cancelled or failed (exit code {code})."),
            None => anyhow::bail!("Setup stopped without returning an exit code."),
        }
    }
}

// The caller holds a verified file handle denying writes and deletion until exit.
fn run_update_setup(setup: &Path) -> Result<SetupResult> {
    let status = Command::new(setup)
        .args(["/S", "/UPDATE"])
        .current_dir(setup.parent().context("Missing installer directory")?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .status()
        .context("Could not start setup")?;
    SetupResult::from_code(status.code())
}

#[test]
fn setup_exit_codes_distinguish_hot_restart_from_reboot() {
    assert_eq!(
        SetupResult::from_code(Some(0)).unwrap(),
        SetupResult::Complete
    );
    for code in [1641, 3010] {
        assert_eq!(
            SetupResult::from_code(Some(code)).unwrap(),
            SetupResult::RebootRequired
        );
    }
    assert!(SetupResult::from_code(Some(1602)).is_err());
}

#[derive(Debug)]
pub struct Recovery {
    pub installed_version: Option<String>,
    pub restart: RestartIntent,
    pub succeeded: bool,
    pub error: Option<String>,
    job: Id,
    awaiting_restart: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    schema: u32,
    job: Id,
    manifest: Manifest,
    sha256: String,
    bytes: u64,
    directory: PathBuf,
    engine_sha256: String,
    restart: RestartIntent,
    phase: Phase,
    error: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Prepared,
    TakenOver,
    Deploying,
    RebootRequired,
    Installed,
    Failed,
}

pub struct VerifiedHandoff {
    root: PathBuf,
    journal: Journal,
    installer: File,
    update_lock: File,
    helper_image: File,
}

pub struct HelperTakeover {
    _process: OwnedHandle,
}

pub(super) fn prepare(
    root: &Path,
    ready: Ready,
    restart: RestartIntent,
) -> Result<VerifiedHandoff> {
    let current = package::current()?;
    let update_lock = lock(root)?;
    if let Some(previous) = existing_journal(root)? {
        ensure!(
            matches!(previous.phase, Phase::Failed)
                && previous.job == ready.job
                && previous.sha256 == ready.sha256,
            "A previous update needs recovery before another installation"
        );
    }
    let mut file = ready.file;
    file.seek(SeekFrom::Start(0))?;
    let (bytes, digest) =
        manifest::verify_setup(&mut file, &ready.manifest, &manifest::public_key()?, || {
            Ok(())
        })?;
    ensure!(
        bytes == ready.bytes && digest == ready.sha256,
        "The downloaded installer changed after verification"
    );
    let job = root.join(ready.job.to_string());
    ensure!(
        ready.manifest.validate()? > manifest::release_version(&current.version)?,
        "The update would downgrade or reinstall the current version"
    );
    let source = std::env::current_exe()?;
    let mut source = package::locked_file(&source)?;
    let engine_sha256 = file_hash(&mut source, 128 * 1024 * 1024)?;
    source.rewind()?;
    let helper = job.join("crosshair-update.exe");
    {
        // A failed takeover can leave an old helper image in this job.
        match fs::remove_file(&helper) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let mut target = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&helper)?;
        std::io::copy(&mut source, &mut target)?;
        target.sync_all()?;
    }
    let mut helper_image = package::locked_file(&helper)?;
    ensure!(
        file_hash(&mut helper_image, 128 * 1024 * 1024)? == engine_sha256,
        "The copied helper differs from the running engine"
    );
    let journal = Journal {
        schema: 2,
        job: ready.job,
        manifest: ready.manifest,
        sha256: digest,
        bytes,
        directory: current.directory,
        engine_sha256,
        restart,
        phase: Phase::Prepared,
        error: None,
    };
    write_journal(root, &journal)?;
    Ok(VerifiedHandoff {
        root: root.to_owned(),
        journal,
        installer: file,
        update_lock,
        helper_image,
    })
}

/// Call after durable state flush. A successful return means a separate,
/// authenticated process has reverified the update and is waiting for this
/// engine to exit. Only then may the engine close its editor/widget and quit.
pub fn launch_handoff(mut handoff: VerifiedHandoff) -> Result<HelperTakeover> {
    let result = launch(&handoff);
    if let Err(error) = &result {
        handoff.journal.phase = Phase::Failed;
        handoff.journal.error = Some(format!("Update handoff failed: {error:#}"));
        let _ = write_journal(&handoff.root, &handoff.journal);
    }
    result
}

fn launch(handoff: &VerifiedHandoff) -> Result<HelperTakeover> {
    unsafe {
        let identity = Identity::current()?;
        ensure!(
            identity.package.is_none(),
            "An update helper must be launched by the installed application"
        );
        let event = owned(CreateEventW(None, true, false, PCWSTR::null())?);
        let parent = duplicate(
            GetCurrentProcess(),
            PROCESS_QUERY_LIMITED_INFORMATION.0 | PROCESS_SYNCHRONIZE.0,
        )?;
        let ready = duplicate(
            raw(&event),
            EVENT_MODIFY_STATE.0 | SYNCHRONIZATION_SYNCHRONIZE.0,
        )?;
        let installer_handle = duplicate(HANDLE(handoff.installer.as_raw_handle()), 0)?;
        let lock_handle = duplicate(HANDLE(handoff.update_lock.as_raw_handle()), 0)?;
        let handles = [
            raw(&ready),
            raw(&parent),
            raw(&installer_handle),
            raw(&lock_handle),
        ];

        let mut attribute_bytes = 0;
        let _ = InitializeProcThreadAttributeList(None, 2, None, &mut attribute_bytes);
        ensure!(
            attribute_bytes > 0 && attribute_bytes < 65536,
            "Invalid process attribute size"
        );
        let mut storage = vec![0_usize; attribute_bytes.div_ceil(size_of::<usize>())];
        let attributes = LPPROC_THREAD_ATTRIBUTE_LIST(storage.as_mut_ptr().cast());
        InitializeProcThreadAttributeList(Some(attributes), 2, None, &mut attribute_bytes)?;
        let _attributes = Attributes(attributes);
        UpdateProcThreadAttribute(
            attributes,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            Some(handles.as_ptr().cast()),
            size_of_val(&handles),
            None,
            None,
        )?;
        let mitigation = PROCESS_CREATION_MITIGATION_POLICY_IMAGE_LOAD_PREFER_SYSTEM32_ALWAYS_ON
            | PROCESS_CREATION_MITIGATION_POLICY_BLOCK_NON_MICROSOFT_BINARIES_ALWAYS_ON;
        UpdateProcThreadAttribute(
            attributes,
            0,
            PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY as usize,
            Some((&mitigation as *const u64).cast()),
            size_of::<u64>(),
            None,
            None,
        )?;
        let helper = handoff
            .root
            .join(handoff.journal.job.to_string())
            .join("crosshair-update.exe");
        let journal = handoff.root.join("current.json");
        let command = format!(
            "\"{}\" --update-helper \"{}\" {} {} {} {}",
            helper.display(),
            journal.display(),
            handles[0].0 as usize,
            handles[1].0 as usize,
            handles[2].0 as usize,
            handles[3].0 as usize
        );
        let executable = package::wide_path(&helper);
        let mut command = wide(&command);
        let directory = package::wide_path(helper.parent().unwrap());
        let startup = STARTUPINFOEXW {
            StartupInfo: STARTUPINFOW {
                cb: size_of::<STARTUPINFOEXW>() as u32,
                ..Default::default()
            },
            lpAttributeList: attributes,
        };
        let mut process = PROCESS_INFORMATION::default();
        CreateProcessW(
            PCWSTR(executable.as_ptr()),
            Some(PWSTR(command.as_mut_ptr())),
            None,
            None,
            true,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_SUSPENDED | CREATE_NO_WINDOW,
            None,
            PCWSTR(directory.as_ptr()),
            &startup.StartupInfo,
            &mut process,
        )?;
        let process_handle = owned(process.hProcess);
        let thread = owned(process.hThread);
        let validate = (|| {
            let helper_identity = Identity::process(process.dwProcessId)?;
            ensure!(
                helper_identity.package.is_none(),
                "The update helper unexpectedly has package identity"
            );
            ensure!(
                helper_identity.user_sid == identity.user_sid
                    && helper_identity.logon_sid == identity.logon_sid
                    && helper_identity.session == identity.session
                    && helper_identity.image == helper.canonicalize()?,
                "Update helper identity mismatch"
            );
            ensure!(
                ResumeThread(raw(&thread)) != u32::MAX,
                "Could not start the update helper"
            );
            let wait = WaitForMultipleObjects(&[raw(&event), raw(&process_handle)], false, 30_000);
            ensure!(
                wait == WAIT_OBJECT_0,
                "The update helper failed to take over within 30 seconds"
            );
            Ok(())
        })();
        if let Err(error) = validate {
            let _ = TerminateProcess(raw(&process_handle), 1);
            let _ = WaitForSingleObject(raw(&process_handle), 5000);
            return Err(error);
        }
        // Keep the copied image locked through creation. The child owns its
        // installer and update-lock handles independently of this process.
        let _ = &handoff.helper_image;
        Ok(HelperTakeover {
            _process: process_handle,
        })
    }
}

pub fn run_helper(arguments: &[String]) -> Result<()> {
    ensure!(arguments.len() == 5, "Invalid update helper arguments");
    unsafe {
        SetDllDirectoryW(windows::core::w!(""))?;
    }
    let own = Identity::current()?;
    ensure!(
        own.package.is_none(),
        "The update helper must run outside package identity"
    );
    let journal_path = PathBuf::from(&arguments[0]).canonicalize()?;
    let root = journal_path
        .parent()
        .context("Missing update directory")?
        .to_owned();
    ensure!(
        journal_path
            .file_name()
            .is_some_and(|name| name == "current.json"),
        "Invalid update journal name"
    );
    let mut journal = read_journal(&root)?;
    let job = root.join(journal.job.to_string()).canonicalize()?;
    ensure!(
        own.image == job.join("crosshair-update.exe") && job.parent() == Some(root.as_path()),
        "The update helper is outside its private staging directory"
    );
    let inherited = arguments[1..]
        .iter()
        .map(|value| -> Result<OwnedHandle> {
            let value: usize = value.parse()?;
            ensure!(
                value > 0 && value < isize::MAX as usize,
                "Invalid inherited update handle"
            );
            let handle = HANDLE(value as _);
            let mut flags = 0;
            unsafe {
                GetHandleInformation(handle, &mut flags)?;
                Ok(owned(handle))
            }
        })
        .collect::<Result<Vec<_>>>()?;
    let mut handles = inherited.into_iter();
    let event = handles.next().unwrap();
    let parent = handles.next().unwrap();
    let mut file = File::from(handles.next().unwrap());
    let update_lock = File::from(handles.next().unwrap());
    let mut verified_engine = None;
    let result = (|| {
        let parent_id = unsafe { GetProcessId(raw(&parent)) };
        ensure!(parent_id != 0, "Invalid update parent process");
        let parent_identity = Identity::process(parent_id)?;
        ensure!(
            parent_identity.package.is_none()
                && parent_identity.image
                    == journal
                        .directory
                        .join("crosshair-engine.exe")
                        .canonicalize()?
                && parent_identity.user_sid == own.user_sid
                && parent_identity.logon_sid == own.logon_sid
                && parent_identity.session == own.session,
            "Update parent identity mismatch"
        );
        ensure!(
            parent_identity
                .image
                .file_name()
                .is_some_and(|name| name == "crosshair-engine.exe"),
            "Unexpected update parent executable"
        );
        verify_coordinator_images(&parent_identity.image, &own.image, &journal.engine_sha256)?;
        ensure!(
            file_path(&file)? == job.join("setup.exe").canonicalize()?,
            "The inherited update handle refers to another file"
        );
        file.seek(SeekFrom::Start(0))?;
        let (bytes, hash) = manifest::verify_setup(
            &mut file,
            &journal.manifest,
            &manifest::public_key()?,
            || Ok(()),
        )?;
        ensure!(
            hash == journal.sha256 && bytes == journal.bytes,
            "The update changed during handoff"
        );
        let installed = Channel::Stable
            .installation_for(&parent_identity.image)?
            .context("The desktop installation is missing")?;
        ensure!(
            installed.directory.canonicalize()? == journal.directory.canonicalize()?
                && manifest::release_version(&installed.version)? < journal.manifest.validate()?,
            "The installation changed or already has this version"
        );
        verified_engine = Some(parent_identity.image.clone());
        journal.phase = Phase::TakenOver;
        write_journal(&root, &journal)?;
        unsafe {
            SetEvent(raw(&event))?;
        }
        ensure!(
            unsafe { WaitForSingleObject(raw(&parent), 30_000) } == WAIT_OBJECT_0,
            "The application did not close; no installation was attempted"
        );
        wait_for_desktop_editor(&parent_identity)?;
        journal.phase = Phase::Deploying;
        write_journal(&root, &journal)?;
        if run_update_setup(&job.join("setup.exe"))? == SetupResult::RebootRequired {
            journal.phase = Phase::RebootRequired;
            return Ok(());
        }
        let installed = Channel::Stable
            .installation_for(&parent_identity.image)?
            .context("Windows did not register the updated desktop app")?;
        ensure!(
            installed.version == journal.manifest.version
                && installed.directory.canonicalize()? == journal.directory.canonicalize()?,
            "Setup returned a different desktop installation or version"
        );
        journal.phase = Phase::Installed;
        Ok(())
    })();
    if let Err(error) = &result {
        journal.phase = Phase::Failed;
        journal.error = Some(format!("{error:#}").chars().take(1024).collect());
    }
    write_journal(&root, &journal)?;
    // The new engine must acquire this lock during reconciliation, so release it
    // before activation. The verified installer stays locked through setup.
    drop(file);
    drop(update_lock);
    if matches!(journal.phase, Phase::RebootRequired) {
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW};
        unsafe {
            MessageBoxW(
                None,
                windows::core::w!("Restart Windows to finish updating crosshair-rs."),
                windows::core::w!("crosshair-rs"),
                MB_OK | MB_ICONINFORMATION,
            );
        }
        return Ok(());
    }
    if let Some(engine) = verified_engine
        && unsafe { WaitForSingleObject(raw(&parent), 0) } == WAIT_OBJECT_0
    {
        let installed = Channel::Stable
            .installation_for(&engine)?
            .context("Reopen crosshair-rs after setup finishes")?;
        ensure!(
            installed.directory.canonicalize()? == journal.directory.canonicalize()?,
            "Desktop installation moved during the update"
        );
        std::process::Command::new(installed.directory.join("crosshair-engine.exe"))
            .arg(RESUME_ARGUMENT)
            .current_dir(installed.directory)
            .spawn()?;
    }
    result
}

fn wait_for_desktop_editor(parent: &Identity) -> Result<()> {
    unsafe {
        let snapshot = owned(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?);
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        Process32FirstW(raw(&snapshot), &mut entry)?;
        let mut processes = Vec::new();
        loop {
            let end = entry
                .szExeFile
                .iter()
                .position(|value| *value == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
            if name.eq_ignore_ascii_case("crosshair-editor.exe")
                && let Ok(handle) = OpenProcess(
                    PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
                    false,
                    entry.th32ProcessID,
                )
            {
                let handle = owned(handle);
                if let Ok(identity) = Identity::from_handle(raw(&handle))
                    && identity.user_sid == parent.user_sid
                    && identity.logon_sid == parent.logon_sid
                    && identity.session == parent.session
                    && identity.package.is_none()
                    && identity.image == parent.image.with_file_name("crosshair-editor.exe")
                {
                    ensure!(
                        processes.len() < 64,
                        "Too many application windows remain open for a safe update"
                    );
                    processes.push(handle);
                }
            }
            if let Err(error) = Process32NextW(raw(&snapshot), &mut entry) {
                ensure!(
                    error.code() == windows::core::HRESULT::from_win32(ERROR_NO_MORE_FILES.0),
                    "Could not finish checking application shutdown: {error}"
                );
                break;
            }
        }
        if !processes.is_empty() {
            let handles: Vec<_> = processes.iter().map(raw).collect();
            ensure!(
                WaitForMultipleObjects(&handles, true, 15_000) == WAIT_OBJECT_0,
                "The editor did not close within 15 seconds; the current version was preserved"
            );
        }
        Ok(())
    }
}

const RESUME_ARGUMENT: &str = "--resume-update";

pub fn recover(data_root: &Path) -> Result<Option<Recovery>> {
    let root = data_root.join("updates");
    if !root.try_exists()? {
        return Ok(None);
    }
    let _lock = lock(&root)?;
    let journal = match existing_journal(&root) {
        Ok(Some(journal)) => journal,
        Ok(None) => return Ok(None),
        // Never apply restart intent or acknowledge a damaged record.
        Err(error) if error.is::<InvalidJournal>() => return Ok(None),
        Err(error) => return Err(error),
    };
    let recovery = reconcile(
        journal,
        Channel::Stable.installation_for(&std::env::current_exe()?.canonicalize()?)?,
        crosshair_core::protocol::PRODUCT_VERSION,
    )?;
    Ok(Some(recovery))
}

fn reconcile(journal: Journal, installed: Option<Installation>, running: &str) -> Result<Recovery> {
    let target = journal.manifest.validate()?;
    let running = manifest::release_version(running)?;
    let registered = installed
        .filter(|app| app.directory == journal.directory)
        .map(|app| manifest::release_version(&app.version))
        .transpose()?;
    let registered_target = registered.as_ref().is_some_and(|v| v >= &target);
    let desktop_updated = registered_target && registered.as_ref() == Some(&running);
    let succeeded =
        desktop_updated && matches!(journal.phase, Phase::Installed | Phase::RebootRequired);
    let awaiting_restart =
        matches!(journal.phase, Phase::RebootRequired) && registered_target && !succeeded;
    Ok(Recovery {
        installed_version: Some(running.to_string()),
        awaiting_restart,
        restart: journal.restart,
        succeeded,
        error: if succeeded {
            None
        } else if awaiting_restart {
            Some("Restart Windows to finish updating crosshair-rs.".into())
        } else if desktop_updated {
            let error = journal
                .error
                .unwrap_or_else(|| "Setup was interrupted.".into());
            Some(format!(
                "{error} The desktop app was updated. Run the release installer again to finish setup."
            ))
        } else {
            Some(journal.error.unwrap_or_else(|| "The update was interrupted. The installed version was preserved; retry from Settings.".into()))
        },
        job: journal.job,
    })
}

/// Acknowledge only after the engine has applied and durably saved restart
/// intent. A crash before this call keeps that intent available on next launch.
pub fn acknowledge_recovery(data_root: &Path, recovery: &Recovery) -> Result<()> {
    if recovery.awaiting_restart {
        return Ok(());
    }
    let root = data_root.join("updates");
    let _lock = lock(&root)?;
    ensure!(
        read_journal(&root)?.job == recovery.job,
        "The recovery journal changed"
    );
    fs::remove_file(root.join("current.json"))?;
    clean_job(&root, recovery.job);
    Ok(())
}

pub(super) fn clean_job(root: &Path, job: Id) {
    let directory = root.join(job.to_string());
    if fs::symlink_metadata(&directory).is_ok_and(|metadata| {
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 && metadata.is_dir()
    }) {
        for name in ["setup.exe", "package.msix", "crosshair-update.exe"] {
            let _ = fs::remove_file(directory.join(name));
        }
        let _ = fs::remove_dir(directory);
    }
}

pub(super) fn clean_orphans(root: &Path) -> Result<()> {
    let _lock = lock(root)?;
    let keep = existing_journal(root)?.map(|journal| journal.job);
    // Only our UUID directories and known file names are eligible. Never recurse
    // through links or delete unrelated contents, even in private staging.
    for entry in fs::read_dir(root)?.take(256) {
        let entry = entry?;
        if let Some(job) = entry
            .file_name()
            .to_str()
            .and_then(|name| Id::parse_str(name).ok())
            && Some(job) != keep
        {
            clean_job(root, job);
        }
    }
    Ok(())
}

pub(super) fn private_directory(path: &Path) -> Result<()> {
    fs::create_dir_all(path)?;
    ensure!(
        fs::symlink_metadata(path)?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0,
        "The update directory cannot be a reparse point"
    );
    let user = Identity::current()?.user_sid;
    let descriptor = wide(&format!("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;{user})"));
    let path = package::wide_path(path);
    unsafe {
        let mut security = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(descriptor.as_ptr()),
            SDDL_REVISION_1,
            &mut security,
            None,
        )?;
        let mut present = windows::core::BOOL::default();
        let mut defaulted = windows::core::BOOL::default();
        let mut acl = std::ptr::null_mut();
        let result = (|| {
            GetSecurityDescriptorDacl(security, &mut present, &mut acl, &mut defaulted)?;
            SetNamedSecurityInfoW(
                PCWSTR(path.as_ptr()),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(acl),
                None,
            )
            .ok()?;
            Ok(())
        })();
        LocalFree(Some(HLOCAL(security.0)));
        result
    }
}

pub(super) fn lock(root: &Path) -> Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(root.join("update.lock"))
        .context("Another update coordinator is active; wait for installation to finish")
}

fn existing_journal(root: &Path) -> Result<Option<Journal>> {
    match fs::symlink_metadata(root.join("current.json")) {
        Ok(_) => read_journal(root).map(Some),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

#[derive(Debug)]
pub(super) struct InvalidJournal(&'static str);

impl std::fmt::Display for InvalidJournal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

fn read_journal(root: &Path) -> Result<Journal> {
    let file = package::locked_file(&root.join("current.json"))?;
    ensure!(
        file.metadata()?.len() <= manifest::MAX_MANIFEST + 4096,
        InvalidJournal("Update recovery journal exceeds its limit")
    );
    let mut bytes = Vec::new();
    file.take(manifest::MAX_MANIFEST + 4097)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= manifest::MAX_MANIFEST + 4096,
        InvalidJournal("Update recovery journal grew beyond its limit")
    );
    parse_journal(&bytes).context(InvalidJournal("Invalid update recovery journal"))
}

fn parse_journal(bytes: &[u8]) -> Result<Journal> {
    let journal: Journal = serde_json::from_slice(bytes)?;
    ensure!(
        journal.schema == 2 && journal.bytes > 0 && journal.bytes <= manifest::MAX_PACKAGE,
        "Invalid update recovery journal"
    );
    journal.manifest.validate()?;
    for digest in [&journal.sha256, &journal.engine_sha256] {
        ensure!(
            digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid update recovery hash"
        );
    }
    ensure!(
        journal.directory.is_absolute(),
        "Invalid desktop installation path"
    );
    Ok(journal)
}

fn write_journal(root: &Path, journal: &Journal) -> Result<()> {
    let path = root.join(format!("journal-{}.tmp", Id::new_v4()));
    let result = (|| {
        let bytes = serde_json::to_vec(journal)?;
        ensure!(
            bytes.len() as u64 <= manifest::MAX_MANIFEST + 4096,
            "Update recovery journal exceeds its limit"
        );
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        let source = package::wide_path(&path);
        let target = package::wide_path(&root.join("current.json"));
        unsafe {
            MoveFileExW(
                PCWSTR(source.as_ptr()),
                PCWSTR(target.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

// Close these deny-delete handles before the coordinator releases the engine for replacement.
fn verify_coordinator_images(parent: &Path, coordinator: &Path, digest: &str) -> Result<()> {
    for image in [parent, coordinator] {
        let mut file = package::locked_file(image)?;
        ensure!(
            file_hash(&mut file, 128 * 1024 * 1024)? == digest,
            "The update helper does not match the running engine"
        );
    }
    Ok(())
}

fn file_hash(file: &mut File, maximum: u64) -> Result<String> {
    file.seek(SeekFrom::Start(0))?;
    let mut hash = Sha256::new();
    let mut size = 0_u64;
    let mut buffer = [0; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        size += count as u64;
        ensure!(size <= maximum, "Update helper exceeds its size limit");
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn file_path(file: &File) -> Result<PathBuf> {
    let mut buffer = vec![0_u16; 32768];
    let count = unsafe {
        GetFinalPathNameByHandleW(
            HANDLE(file.as_raw_handle()),
            &mut buffer,
            FILE_NAME_NORMALIZED,
        )
    } as usize;
    ensure!(
        count > 0 && count < buffer.len(),
        "Could not inspect the inherited update handle"
    );
    Ok(PathBuf::from(String::from_utf16(&buffer[..count])?).canonicalize()?)
}

unsafe fn duplicate(handle: HANDLE, rights: u32) -> Result<OwnedHandle> {
    unsafe {
        let mut copy = HANDLE::default();
        DuplicateHandle(
            GetCurrentProcess(),
            handle,
            GetCurrentProcess(),
            &mut copy,
            rights,
            true,
            if rights == 0 {
                DUPLICATE_SAME_ACCESS
            } else {
                DUPLICATE_HANDLE_OPTIONS(0)
            },
        )?;
        Ok(owned(copy))
    }
}
struct Attributes(LPPROC_THREAD_ATTRIBUTE_LIST);
impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe {
            DeleteProcThreadAttributeList(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coordinator_verification_releases_the_installed_engine_for_replacement() {
        let directory = tempfile::tempdir().unwrap();
        let engine = directory.path().join("crosshair-engine.exe");
        let coordinator = std::env::current_exe().unwrap();
        let replacement = directory.path().join("next-engine.exe");
        fs::copy(&coordinator, &engine).unwrap();
        fs::write(&replacement, b"new engine").unwrap();
        let digest = file_hash(&mut File::open(&coordinator).unwrap(), 128 * 1024 * 1024).unwrap();
        verify_coordinator_images(&engine, &coordinator, &digest).unwrap();
        // This test process is the live coordinator whose image we just verified.
        fs::rename(&replacement, &engine).unwrap();
        assert_eq!(fs::read(&engine).unwrap(), b"new engine");
        assert!(verify_coordinator_images(&engine, &coordinator, &digest).is_err());
    }

    #[test]
    fn helper_activation_arguments_are_accepted_by_the_engine() {
        let options = crate::lifecycle::Options::parse(&[RESUME_ARGUMENT.into()]).unwrap();
        assert_eq!(options.scope, "app");
        assert!(!options.startup && !options.restore_visibility && !options.no_input);
        assert!(options.command.is_none() && options.test_data.is_none());
        assert!(crate::lifecycle::Options::parse(&["--unknown".into()]).is_err());
    }

    #[test]
    fn recovered_failure_requires_a_new_check_before_download() {
        let directory = tempfile::tempdir().unwrap();
        let updates = crate::updates::Updates::new(directory.path().to_owned(), |_| {}).unwrap();
        updates.report_recovery(&Recovery {
            installed_version: Some("0.1.0-alpha.0".into()),
            restart: RestartIntent {
                visible: true,
                reopen_editor: true,
            },
            succeeded: false,
            awaiting_restart: false,
            error: Some("Installation was cancelled".into()),
            job: Id::new_v4(),
        });
        let status = updates.status();
        assert_eq!(status.phase, crosshair_core::protocol::UpdatePhase::Failed);
        assert!(status.version.is_none());
        assert_eq!(status.error.as_deref(), Some("Installation was cancelled"));
        assert!(updates.download().is_err());
    }

    fn journal() -> Journal {
        Journal {
            schema: 2,
            job: Id::new_v4(),
            manifest: crate::updates::tests::release(),
            sha256: "a".repeat(64),
            bytes: 42,
            directory: std::env::temp_dir(),
            engine_sha256: "b".repeat(64),
            restart: RestartIntent {
                visible: false,
                reopen_editor: true,
            },
            phase: Phase::Prepared,
            error: None,
        }
    }

    #[test]
    fn pending_reboot_only_completes_when_the_installed_engine_runs() {
        let reconcile_version = |registered: &str, running: &str| {
            let mut journal = journal();
            journal.phase = Phase::RebootRequired;
            let installed = Installation {
                channel: Channel::Stable,
                directory: journal.directory.clone(),
                version: registered.into(),
            };
            reconcile(journal, Some(installed), running).unwrap()
        };
        let waiting = reconcile_version("1.2.3", "1.2.2");
        assert!(waiting.awaiting_restart && !waiting.succeeded);
        assert_eq!(waiting.installed_version.as_deref(), Some("1.2.2"));
        let restarted = reconcile_version("1.2.3", "1.2.3");
        assert!(restarted.succeeded && !restarted.awaiting_restart);
        let rolled_back = reconcile_version("1.2.2", "1.2.2");
        assert!(!rolled_back.succeeded && !rolled_back.awaiting_restart);
    }

    #[test]
    fn a_desktop_version_change_cannot_hide_an_unfinished_component_install() {
        for phase in [Phase::Deploying, Phase::Failed] {
            let mut journal = journal();
            journal.phase = phase;
            let installed = Installation {
                channel: Channel::Stable,
                directory: journal.directory.clone(),
                version: journal.manifest.version.clone(),
            };
            let result = reconcile(journal, Some(installed), "1.2.3").unwrap();
            assert!(!result.succeeded && !result.awaiting_restart);
            assert!(
                result
                    .error
                    .unwrap()
                    .contains("Run the release installer again")
            );
        }
    }

    #[test]
    fn durable_journal_retains_restart_intent_and_install_failure() {
        let directory = tempfile::tempdir().unwrap();
        let mut value = journal();
        write_journal(directory.path(), &value).unwrap();
        let read = read_journal(directory.path()).unwrap();
        assert_eq!(read.job, value.job);
        assert!(!read.restart.visible && read.restart.reopen_editor);
        value.phase = Phase::Failed;
        value.error = Some("fixture deployment denial".into());
        write_journal(directory.path(), &value).unwrap();
        assert_eq!(read_journal(directory.path()).unwrap().error, value.error);
        let path = directory.path().join("current.json");
        let mut bytes = serde_json::to_vec(&value).unwrap();
        bytes.resize(manifest::MAX_MANIFEST as usize + 4096, b' ');
        fs::write(&path, &bytes).unwrap();
        assert_eq!(read_journal(directory.path()).unwrap().job, value.job);
        bytes.push(b' ');
        fs::write(&path, bytes).unwrap();
        assert_eq!(
            read_journal(directory.path()).err().unwrap().to_string(),
            "Update recovery journal exceeds its limit"
        );
    }

    #[test]
    fn damaged_journal_preserves_all_jobs_without_applying_restart_intent() -> Result<()> {
        let data = tempfile::tempdir()?;
        let root = data.path().join("updates");
        let path = root.join("current.json");
        let mut value = journal();
        let jobs = [value.job, Id::new_v4()].map(|id| root.join(id.to_string()));
        for job in &jobs {
            fs::create_dir_all(job)?;
            fs::write(job.join("setup.exe"), b"fixture")?;
        }
        let mut oversized = serde_json::to_vec(&value)?;
        oversized.resize(manifest::MAX_MANIFEST as usize + 4097, b' ');
        value.schema = 999;
        for bytes in [
            br#"{"schema":1"#.to_vec(),
            serde_json::to_vec(&value)?,
            oversized,
        ] {
            fs::write(&path, &bytes)?;
            assert!(existing_journal(&root).is_err());
            assert!(recover(data.path())?.is_none());
            let updates = crate::updates::Updates::new(data.path().into(), |_| {})?;
            let status = updates.status();
            assert_eq!(status.phase, crosshair_core::protocol::UpdatePhase::Failed);
            assert!(status.version.is_none() && status.error.is_some());
            assert_eq!(fs::read(&path)?, bytes);
            for job in &jobs {
                assert_eq!(fs::read(job.join("setup.exe"))?, b"fixture");
            }
        }

        let _busy = OpenOptions::new().read(true).share_mode(0).open(path)?;
        assert!(recover(data.path()).is_err());
        assert!(crate::updates::Updates::new(data.path().into(), |_| {}).is_err());
        Ok(())
    }

    #[test]
    fn startup_cleanup_keeps_the_recovery_job_and_unrelated_files() {
        let directory = tempfile::tempdir().unwrap();
        let value = journal();
        let keep = directory.path().join(value.job.to_string());
        let orphan = Id::new_v4();
        let remove = directory.path().join(orphan.to_string());
        fs::create_dir(&keep).unwrap();
        fs::create_dir(&remove).unwrap();
        fs::write(keep.join("package.msix"), b"fixture").unwrap();
        fs::write(keep.join("setup.exe"), b"fixture").unwrap();
        fs::write(remove.join("package.msix"), b"fixture").unwrap();
        fs::write(remove.join("setup.exe"), b"fixture").unwrap();
        fs::write(directory.path().join("unrelated.txt"), b"keep").unwrap();
        write_journal(directory.path(), &value).unwrap();
        clean_orphans(directory.path()).unwrap();
        assert!(keep.join("package.msix").exists());
        assert!(keep.join("setup.exe").exists());
        assert!(!remove.exists());
        assert!(directory.path().join("unrelated.txt").exists());
    }
}
