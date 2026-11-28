use base64::{Engine, engine::general_purpose::STANDARD};
use minisign_verify::PublicKey;

use super::{
    http::Cancellation,
    manifest::{self, Artifact, Manifest, Platforms},
};

// Public RFC 8032 section 7.1 test vector 1, framed as Minisign with test key ID
// 5445535400000001. It is never used by production key selection. No secret or
// signing operation is needed by the tests.
const KEY: &str = "RWRURVNUAAAAAddamAGCsQq31Uv+08lkBzoO4XLz2qYjJa8CGmj3B1Ea";
const SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHB1YmxpYyBSRkMgODAzMiB0ZXN0IHZlY3RvcjsgbmV2ZXIgYSByZWxlYXNlIGtleQpSVVJVUlZOVUFBQUFBVGo1NEJCUHJHRmJnNk9VeGdFTmNyU2lreEVRMkFaNytBRlpzR3VUMU1mY1FKaFpCRFdZbmJXQXFIMVNJMlNVeDJjUlp1dWRvUXFDTFlodldIallVZ0U9CnRydXN0ZWQgY29tbWVudDogZGVza3RvcDoxLjIuMwoxWDNPSlNFdWpWdGRrWlRZeXN0bENIb25FQTFtZmVFSlNINDhGcU4yN2thdWtyZTE1M1o1SmZRbDRSYlRuZGlRRDRuSzZBQ3BiczlralBXcTBQQjVDUT09Cg==";
const WIDGET_SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHB1YmxpYyBSRkMgODAzMiB0ZXN0IHZlY3RvcjsgbmV2ZXIgYSByZWxlYXNlIGtleQpSVVJVUlZOVUFBQUFBVGo1NEJCUHJHRmJnNk9VeGdFTmNyU2lreEVRMkFaNytBRlpzR3VUMU1mY1FKaFpCRFdZbmJXQXFIMVNJMlNVeDJjUlp1dWRvUXFDTFlodldIallVZ0U9CnRydXN0ZWQgY29tbWVudDogZ2FtZWJhcjoxLjIuMwo1OTZqOEdhbysvcUVhSzdoeWtsV3NNT2prWTVuQUhuN2pCSlpwMTN1TzRxbUEzQyt5M3lHTHhMbnVzYWZWY0w5TTJxa1JNWHhObzV3bk9EOFpUZFhCQT09Cg==";
const DATA: &[u8] = b"crosshair-rs synthetic package fixture\n";

pub(super) fn release() -> Manifest {
    Manifest {
        schema_version: 2,
        version: "1.2.3".into(),
        notes: "[Check release notes on GitHub](https://github.com/ohne-b/crosshair-rs/releases/tag/v1.2.3)".into(),
        pub_date: "2026-11-11T12:00:00Z".into(),
        platforms: Platforms { windows: Artifact {
            url: "https://github.com/ohne-b/crosshair-rs/releases/download/v1.2.3/crosshair-rs-1.2.3-windows-x64-setup.exe".into(),
            signature: SIGNATURE.into(),
        }, gamebar: Artifact {
            url: "https://github.com/ohne-b/crosshair-rs/releases/download/v1.2.3/crosshair-rs-1.2.3-windows-x64-gamebar.exe".into(),
            signature: WIDGET_SIGNATURE.into(),
        } },
    }
}

#[test]
fn streamed_signature_authenticates_bytes_and_version_comment() {
    let key = PublicKey::from_base64(KEY).unwrap();
    let release = release();
    let (size, hash) = manifest::verify_setup(&mut &DATA[..], &release, &key, || Ok(())).unwrap();
    assert_eq!(size, DATA.len() as u64);
    assert_eq!(hash.len(), 64);
    assert!(manifest::verify_setup(&mut b"changed".as_slice(), &release, &key, || Ok(())).is_err());
    assert!(
        manifest::verify_setup(
            &mut &DATA[..],
            &release,
            &PublicKey::from_base64("RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3")
                .unwrap(),
            || Ok(())
        )
        .is_err()
    );

    let mut forged = release.clone();
    forged.version = "2.0.0".into();
    forged.notes = forged.notes.replace("1.2.3", "2.0.0");
    for artifact in [&mut forged.platforms.windows, &mut forged.platforms.gamebar] {
        artifact.url = artifact.url.replace("1.2.3", "2.0.0");
        let signature = String::from_utf8(STANDARD.decode(&artifact.signature).unwrap())
            .unwrap()
            .replace(":1.2.3", ":2.0.0");
        artifact.signature = STANDARD.encode(&signature);
    }
    assert!(forged.validate().is_ok()); // Syntactic metadata is still untrusted.
    assert!(manifest::verify_setup(&mut &DATA[..], &forged, &key, || Ok(())).is_err());
}

#[test]
fn desktop_and_widget_require_the_signature_for_the_requested_component() {
    let key = PublicKey::from_base64(KEY).unwrap();
    let mut candidate = release();
    assert!(manifest::verify_setup(&mut &DATA[..], &candidate, &key, || Ok(())).is_ok());
    assert!(manifest::verify_gamebar(&mut &DATA[..], &candidate, &key, || Ok(())).is_ok());
    candidate.platforms.windows.signature = WIDGET_SIGNATURE.into();
    assert!(candidate.validate().is_err());
    let decoded = String::from_utf8(STANDARD.decode(WIDGET_SIGNATURE).unwrap()).unwrap();
    candidate.platforms.windows.signature =
        STANDARD.encode(decoded.replace("gamebar:", "desktop:"));
    assert!(candidate.validate().is_ok());
    assert!(manifest::verify_setup(&mut &DATA[..], &candidate, &key, || Ok(())).is_err());
    assert!(manifest::verify_gamebar(&mut &DATA[..], &candidate, &key, || Ok(())).is_ok());
}

#[test]
fn cancellation_and_reader_failures_never_verify() {
    let cancellation = Cancellation::default();
    cancellation.cancel();
    assert!(
        manifest::verify_setup(
            &mut &DATA[..],
            &release(),
            &PublicKey::from_base64(KEY).unwrap(),
            || cancellation.check()
        )
        .is_err()
    );
    struct Broken;
    impl std::io::Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("fixture disk failure"))
        }
    }
    assert!(
        manifest::verify_setup(
            &mut Broken,
            &release(),
            &PublicKey::from_base64(KEY).unwrap(),
            || Ok(())
        )
        .is_err()
    );
}

#[test]
fn metadata_rejects_oversize_unknown_schema_and_relabeled_versions() {
    assert!(Manifest::parse(&vec![b' '; manifest::MAX_MANIFEST as usize + 1]).is_err());
    let mut value = serde_json::to_value(release()).unwrap();
    value["unknown"] = true.into();
    assert!(Manifest::parse(&serde_json::to_vec(&value).unwrap()).is_err());
    let mut value = release();
    value.schema_version = 1;
    assert!(value.validate().is_err());
    let mut value = release();
    value.version = "1.2.4".into();
    assert!(value.validate().is_err());
    let mut value = release();
    value.notes.push_str("?html=true");
    assert!(value.validate().is_err());
    let mut value = release();
    value.platforms.windows.url.push_str("?other=true");
    assert!(value.validate().is_err());
    let mut value = release();
    value.pub_date = "2026-99-11T12:00:00Z".into();
    assert!(value.validate().is_err());
    let mut value = release();
    value.pub_date = "2025-02-29T12:00:00Z".into();
    assert!(value.validate().is_err());
    value.pub_date = "2024-02-29T12:00:00Z".into();
    assert!(value.validate().is_ok());
    let text = serde_json::to_string(&release()).unwrap();
    let duplicate = text.replace(
        "\"schemaVersion\":2",
        "\"schemaVersion\":2,\"schemaVersion\":2",
    );
    assert!(Manifest::parse(duplicate.as_bytes()).is_err());
    let artifact = serde_json::to_string(release().artifact()).unwrap();
    let duplicate = text.replace(
        &format!("\"windows-x86_64-nsis\":{artifact}"),
        &format!("\"windows-x86_64-nsis\":{artifact},\"windows-x86_64-nsis\":{artifact}"),
    );
    assert!(Manifest::parse(duplicate.as_bytes()).is_err());
}

#[test]
fn versions_use_semver_and_fit_windows_without_downgrading() {
    for invalid in [
        "v1.2.3",
        "1.2",
        "01.2.3",
        "1.2.3-preview.1",
        "1.2.3-alpha.20000",
        "1.2.3-rc.01",
        "1.2.3+meta",
        "65536.0.0",
    ] {
        assert!(manifest::release_version(invalid).is_err(), "{invalid}");
    }
    let old = manifest::release_version("1.9.9").unwrap();
    let new = manifest::release_version("1.10.0").unwrap();
    assert!(new > old);
    assert!(manifest::mapped_version(&new) > manifest::mapped_version(&old));
    assert_eq!(
        manifest::mapped_version(&new),
        (1 << 48) | (10 << 32) | 65535
    );
    let mut previous = None;
    for text in [
        "0.1.0-alpha.0",
        "0.1.0-alpha.1",
        "0.1.0-alpha.19999",
        "0.1.0-beta.0",
        "0.1.0-beta.19999",
        "0.1.0-rc.0",
        "0.1.0-rc.19999",
        "0.1.0",
        "0.1.1-alpha.0",
    ] {
        let version = manifest::release_version(text).unwrap();
        let mapped = manifest::mapped_version(&version);
        if let Some((old, old_mapped)) = previous {
            assert!(version > old && mapped > old_mapped);
        }
        assert_eq!(manifest::product_version(mapped), text);
        previous = Some((version, mapped));
    }
}

#[test]
fn redirects_cannot_change_origin_scheme_port_repository_or_credentials() {
    let initial = manifest::ENDPOINT;
    assert!(manifest::request_target(initial, initial, false).is_ok());
    assert!(
        manifest::request_target(
            "https://github.com/ohne-b/crosshair-rs/releases/download/v1.2.3/latest.json",
            initial,
            true
        )
        .is_ok()
    );
    assert!(manifest::request_target("https://release-assets.githubusercontent.com/github-production-release-asset/12/34?sig=fixture", initial, true).is_ok());
    for url in [
        "http://github.com/ohne-b/crosshair-rs/releases/latest/download/latest.json",
        "https://github.com.evil.test/ohne-b/crosshair-rs/releases/latest/download/latest.json",
        "https://user@release-assets.githubusercontent.com/github-production-release-asset/1/2",
        "https://release-assets.githubusercontent.com:444/github-production-release-asset/1/2",
        "https://release-assets.githubusercontent.com\\@evil.test/github-production-release-asset/1/2",
        "https://github.com/other/crosshair-rs/releases/download/v1.2.3/latest.json",
        "https://github.com/ohne-b/crosshair-rs/releases/download/v1.2.3/../latest.json",
        "https://github.com/ohne-b/crosshair-rs/releases/download/v1.2.3%2flatest.json",
        "https://release-assets.githubusercontent.com/github-production-release-asset/1/2#fragment",
    ] {
        assert!(
            manifest::request_target(url, initial, true).is_err(),
            "{url}"
        );
    }
}

#[test]
fn installer_lock_prevents_replacement() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("fixture.msix");
    std::fs::write(&path, DATA).unwrap();
    let file = super::package::locked_file(&path).unwrap();
    assert!(std::fs::write(&path, b"replacement").is_err());
    assert!(std::fs::remove_file(&path).is_err());
    drop(file);
    std::fs::write(&path, b"replacement after unlocking").unwrap();
}

#[test]
fn missing_release_key_fails_closed_before_network_work() {
    if option_env!("CROSSHAIR_UPDATE_PUBLIC_KEY").is_none() {
        assert!(
            manifest::public_key()
                .unwrap_err()
                .to_string()
                .contains("not configured")
        );
        let directory = tempfile::tempdir().unwrap();
        let updates = super::Updates::new(directory.path().to_owned(), |_| {}).unwrap();
        updates.check(false).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while updates.status().phase == crosshair_core::protocol::UpdatePhase::Checking
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(
            updates.status().phase,
            crosshair_core::protocol::UpdatePhase::Failed
        );
        assert!(
            updates
                .status()
                .error
                .unwrap()
                .contains("verification key is missing")
        );
    }
}

#[test]
fn release_discovery_pins_api_paths_and_matches_metadata_to_the_selected_tag() {
    let api = format!("{}?per_page=100&page=1", super::discovery::API);
    assert_eq!(
        manifest::request_target(&api, &api, false).unwrap().0,
        "api.github.com"
    );
    for wrong in [
        format!("{api}&other=true"),
        api.replace("page=1", "page=11"),
        api.replace("api.github.com", "api.github.com.evil.test"),
        format!("{}/latest/../other", super::discovery::API),
    ] {
        assert!(manifest::request_target(&wrong, &wrong, false).is_err());
        assert!(manifest::request_target(&wrong, &api, true).is_err());
    }
    assert!(
        manifest::request_target(
            "https://release-assets.githubusercontent.com/github-production-release-asset/1/2",
            &api,
            true
        )
        .is_err()
    );
    for file in ["../latest.json", "latest.json?other", "other.exe"] {
        let url = format!("https://github.com/ohne-b/crosshair-rs/releases/download/v1.2.3/{file}");
        assert!(manifest::request_target(&url, &url, false).is_err());
    }
    let bytes = serde_json::to_vec(&release()).unwrap();
    assert!(
        super::discovery::checked_manifest(
            &bytes,
            Some(&manifest::release_version("1.2.3").unwrap()),
            true
        )
        .is_ok()
    );
    assert!(
        super::discovery::checked_manifest(
            &bytes,
            Some(&manifest::release_version("1.2.4").unwrap()),
            true
        )
        .is_err()
    );
}

#[test]
fn switching_update_channels_discards_previous_offers_and_waits_for_active_work() {
    use crosshair_core::protocol::UpdatePhase;
    let directory = tempfile::tempdir().unwrap();
    let updates = super::Updates::new(directory.path().to_owned(), |_| {}).unwrap();
    updates.change(|state| {
        state.available = Some(release());
        state.ready = Some(super::Ready {
            job: crosshair_core::Id::new_v4(),
            manifest: release(),
            file: tempfile::tempfile().unwrap(),
            bytes: DATA.len() as u64,
            sha256: String::new(),
        });
        state.status.phase = UpdatePhase::Available;
        state.status.version = Some(release().version);
        state.worker = Some(std::sync::Arc::new(Cancellation::default()));
    });
    assert!(updates.ensure_idle().is_err());
    updates.change(|state| {
        state.worker = None;
        state.status.phase = UpdatePhase::Installing;
    });
    assert!(updates.ensure_idle().is_err());
    updates.change(|state| state.status.phase = UpdatePhase::Ready);
    updates.ensure_idle().unwrap();
    updates.installation_failed("Installation was cancelled".into());
    assert_eq!(updates.status().phase, UpdatePhase::Ready);
    updates.reset_offer();
    assert_eq!(updates.status().phase, UpdatePhase::Idle);
    assert!(updates.status().version.is_none());
    assert!(updates.download().is_err());
    assert!(
        updates
            .prepare_install(super::RestartIntent {
                visible: true,
                reopen_editor: false
            })
            .is_err()
    );
    updates.installation_failed("The update is not ready to install".into());
    assert_eq!(updates.status().phase, UpdatePhase::Failed);
    assert!(updates.status().version.is_none());
    assert!(updates.download().is_err());
    assert!(
        updates
            .prepare_install(super::RestartIntent {
                visible: true,
                reopen_editor: false
            })
            .is_err()
    );
}

#[test]
#[ignore = "Queries public GitHub release metadata; run deliberately"]
fn public_github_release_discovery() -> anyhow::Result<()> {
    for allow in [false, true] {
        let found = super::discovery::check(allow, &Cancellation::default())?;
        eprintln!(
            "include prereleases {allow}: {:?}",
            found.as_ref().map(|value| &value.version)
        );
        if let Some(value) = found {
            let version = value.validate()?;
            assert!(allow || version.pre.is_empty());
        }
    }
    Ok(())
}

#[test]
fn setup_exit_codes_distinguish_hot_restart_from_reboot() {
    use super::SetupResult;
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
