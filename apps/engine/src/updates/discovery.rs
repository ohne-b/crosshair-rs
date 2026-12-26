use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use semver::Version;
use serde::Deserialize;

use super::{
    http,
    manifest::{self, Manifest},
};

pub const API: &str = "https://api.github.com/repos/ohne-b/crosshair-rs/releases";
const MAX_API: u64 = 2 * 1024 * 1024;
const MAX_HISTORY: u64 = 20 * 1024 * 1024;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
}

fn latest_in_page(bytes: &[u8], latest: &mut Option<(Version, &'static str)>) -> Result<bool> {
    let releases: Vec<Release> =
        serde_json::from_slice(bytes).context("Invalid GitHub release list")?;
    ensure!(
        releases.len() <= 100,
        "GitHub release page exceeds its limit"
    );
    let more = releases.len() == 100;
    for release in releases {
        if !release.draft
            && let Some(tag) = release.tag_name.strip_prefix('v')
            && let Ok(version) = manifest::release_version(tag)
            && latest.as_ref().is_none_or(|(old, _)| version > *old)
            && let Some(filename) = manifest::FILENAMES
                .into_iter()
                .find(|name| release.assets.iter().any(|asset| asset.name == *name))
        {
            *latest = Some((version, filename));
        }
    }
    Ok(more)
}

pub fn check(
    allow_prereleases: bool,
    cancellation: &http::Cancellation,
) -> Result<Option<Manifest>> {
    let started = Instant::now();
    discover(allow_prereleases, |url: &str, limit| -> Result<Vec<u8>> {
        let remaining = Duration::from_secs(20).saturating_sub(started.elapsed());
        ensure!(!remaining.is_zero(), "Update check timed out");
        let mut bytes = Vec::new();
        http::download(url, &mut bytes, limit, remaining, cancellation, |_, _| {})?;
        Ok(bytes)
    })
}

fn discover(
    allow_prereleases: bool,
    mut fetch: impl FnMut(&str, u64) -> Result<Vec<u8>>,
) -> Result<Option<Manifest>> {
    if !allow_prereleases {
        // A missing transition asset can mean the publisher has returned to latest.json.
        for filename in manifest::FILENAMES {
            match fetch(&manifest::stable_endpoint(filename), manifest::MAX_MANIFEST) {
                Ok(bytes) => return available_manifest(&bytes, None, false),
                Err(error) if http::is_not_found(&error) => continue,
                Err(error) => return Err(error),
            }
        }
        return match fetch(&format!("{API}/latest"), MAX_API) {
            Err(error) if http::is_not_found(&error) => Ok(None),
            Err(error) => Err(error),
            Ok(_) => anyhow::bail!("The latest release is missing update metadata"),
        };
    }

    let mut latest = None;
    let mut remaining = MAX_HISTORY;
    for page in 1.. {
        ensure!(remaining > 0, "Release history exceeds the download budget");
        let bytes = fetch(
            &format!("{API}?per_page=100&page={page}"),
            MAX_API.min(remaining),
        )?;
        remaining -= bytes.len() as u64;
        if !latest_in_page(&bytes, &mut latest)? {
            break;
        }
    }
    let Some((version, filename)) = latest else {
        return Ok(None);
    };
    let url = format!("{}download/v{version}/{filename}", manifest::RELEASES);
    available_manifest(&fetch(&url, manifest::MAX_MANIFEST)?, Some(&version), true)
}

// A desktop release candidate can be newer than Latest while Latest still uses
// the old, MSIX-only schema. It must never try to install that release.
fn available_manifest(
    bytes: &[u8],
    expected: Option<&Version>,
    allow_prereleases: bool,
) -> Result<Option<Manifest>> {
    #[derive(Deserialize)]
    struct Header {
        #[serde(rename = "schemaVersion")]
        schema: u32,
        version: String,
        #[cfg(target_os = "linux")]
        #[serde(default)]
        platforms: std::collections::BTreeMap<String, serde::de::IgnoredAny>,
    }
    ensure!(
        bytes.len() as u64 <= manifest::MAX_MANIFEST,
        "Update metadata exceeds 64 KiB"
    );
    let header: Header = serde_json::from_slice(bytes)?;
    let legacy = header.schema == 1;
    // A Linux preview may predate the first stable release with Linux packages.
    #[cfg(target_os = "linux")]
    let legacy = legacy
        || (header.schema == 2
            && header.platforms.len() == 1
            && header.platforms.contains_key("windows-x86_64-nsis"));
    if legacy {
        let version = manifest::release_version(&header.version)?;
        ensure!(
            expected.is_none_or(|v| *v == version) && (allow_prereleases || version.pre.is_empty()),
            "Unexpected legacy release version"
        );
        ensure!(
            version <= manifest::release_version(crosshair_core::protocol::PRODUCT_VERSION)?,
            "This release has no compatible installer. Open Releases for installation instructions."
        );
        return Ok(None);
    }
    checked_manifest(bytes, expected, allow_prereleases).map(Some)
}

pub(super) fn checked_manifest(
    bytes: &[u8],
    expected: Option<&Version>,
    allow_prereleases: bool,
) -> Result<Manifest> {
    let manifest = Manifest::parse(bytes)?;
    let version = manifest.validate()?;
    ensure!(
        allow_prereleases || version.pre.is_empty(),
        "The stable update endpoint returned a prerelease"
    );
    ensure!(
        expected.is_none_or(|expected| expected == &version),
        "Update metadata does not match the selected release"
    );
    Ok(manifest)
}

pub fn api_target(url: &str) -> Option<String> {
    if url == format!("{API}/latest")
        || url
            .strip_prefix(&format!("{API}?per_page=100&page="))
            .is_some_and(|page| {
                !page.is_empty()
                    && !page.starts_with('0')
                    && page.bytes().all(|b| b.is_ascii_digit())
            })
    {
        Some(url["https://api.github.com".len()..].into())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_msix_release_never_offers_a_downgrade_to_a_desktop_candidate() {
        let bytes = br#"{"schemaVersion":1,"version":"0.1.0"}"#;
        assert!(available_manifest(bytes, None, false).unwrap().is_none());
        assert!(available_manifest(bytes, Some(&Version::new(1, 0, 0)), true).is_err());
        assert!(
            available_manifest(br#"{"schemaVersion":1,"version":"65535.0.0"}"#, None, false)
                .is_err()
        );
    }

    #[test]
    fn no_stable_release_is_normal_but_missing_assets_and_api_failures_are_errors() {
        let mut calls = Vec::new();
        let result = discover(false, |url, _| {
            calls.push(url.to_owned());
            Err(http::HttpStatus(404).into())
        })
        .unwrap();
        assert!(result.is_none());
        assert_eq!(
            calls,
            [
                manifest::stable_endpoint("latest-v2.json"),
                manifest::stable_endpoint("latest.json"),
                format!("{API}/latest")
            ]
        );
        for api_status in [200, 403, 500] {
            assert!(
                discover(false, |url, _| {
                    if url != format!("{API}/latest") {
                        Err(http::HttpStatus(404).into())
                    } else if api_status == 200 {
                        Ok(b"{}".to_vec())
                    } else {
                        Err(http::HttpStatus(api_status).into())
                    }
                })
                .is_err()
            );
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_older_windows_only_release_does_not_break_linux_previews() {
        let check = |version: &str| {
            discover(false, |url, _| {
                if url == manifest::stable_endpoint("latest-v2.json") {
                    Err(http::HttpStatus(404).into())
                } else {
                    Ok(serde_json::to_vec(&serde_json::json!({
                        "schemaVersion": 2, "version": version, "platforms": {"windows-x86_64-nsis": {}}
                    }))?)
                }
            })
        };
        assert!(check("0.1.0").unwrap().is_none());
        assert!(check("65535.0.0").is_err());
    }

    #[cfg(windows)]
    use super::super::tests::release;
    #[cfg(target_os = "linux")]
    use manifest::tests::release;

    #[test]
    fn presentation_metadata_is_optional() {
        let mut value = serde_json::to_value(release()).unwrap();
        Manifest::parse(&serde_json::to_vec(&value).unwrap()).unwrap();
        value["notes"] = "Read the changelog".into();
        value["pub_date"] = "2026-12-01T10:00:00.000Z".into();
        Manifest::parse(&serde_json::to_vec(&value).unwrap()).unwrap();
    }

    #[test]
    fn stable_falls_back_only_on_missing_metadata() {
        let release = release();
        for filename in manifest::FILENAMES {
            let mut calls = Vec::new();
            let result = discover(false, |url, _| {
                calls.push(url.to_owned());
                if url != manifest::stable_endpoint(filename) {
                    return Err(http::HttpStatus(404).into());
                }
                Ok(serde_json::to_vec(&release)?)
            });
            assert_eq!(result.unwrap().unwrap().version, release.version);
            let endpoints = manifest::FILENAMES.map(manifest::stable_endpoint);
            assert!(endpoints.starts_with(&calls));
        }
        for response in [Ok(b"{}".to_vec()), Err(http::HttpStatus(500).into())] {
            let mut response = Some(response);
            assert!(discover(false, |_, _| response.take().unwrap()).is_err());
        }
    }

    #[test]
    fn prerelease_checks_follow_the_selected_tag_through_manifest_migration() {
        let release = release();
        let tag = format!("v{}", release.version);
        for (assets, expected) in [
            (vec!["latest.json", "latest-v2.json"], "latest-v2.json"),
            (vec!["latest.json"], "latest.json"),
        ] {
            let assets: Vec<_> = assets
                .into_iter()
                .map(|name| serde_json::json!({"name": name}))
                .collect();
            let page = serde_json::json!([
                {"tag_name": tag, "draft": false, "assets": assets},
                {"tag_name": "v1.2.3-rc.1", "draft": false, "assets": [{"name": "latest-v2.json"}]}
            ]);
            let selected = discover(true, |url, _| {
                if url == format!("{API}?per_page=100&page=1") {
                    return Ok(serde_json::to_vec(&page)?);
                }
                assert_eq!(
                    url,
                    format!("{}download/{tag}/{expected}", manifest::RELEASES)
                );
                Ok(serde_json::to_vec(&release)?)
            })
            .unwrap()
            .unwrap();
            assert_eq!(selected.version, release.version);
        }
    }

    #[test]
    fn release_pages_are_bounded_and_empty_history_is_normal() {
        assert!(discover(true, |_, _| Ok(b"[]".to_vec())).unwrap().is_none());
        let entries =
            vec![serde_json::json!({"tag_name":"unrelated","draft":false,"assets":[]}); 100];
        let full = serde_json::to_vec(&entries).unwrap();
        let mut calls = 0;
        assert!(
            discover(true, |url, limit| {
                calls += 1;
                assert_eq!(url, format!("{API}?per_page=100&page={calls}"));
                assert_eq!(limit, MAX_API);
                Ok(if calls <= 10 {
                    full.clone()
                } else {
                    b"[]".to_vec()
                })
            })
            .unwrap()
            .is_none()
        );
        assert_eq!(calls, 11);
        assert!(
            discover(true, |_, limit| {
                let mut page = full.clone();
                page.resize(limit as usize, b' ');
                Ok(page)
            })
            .is_err()
        );
    }

    #[test]
    fn discovery_uses_semver_and_ignores_drafts_invalid_tags_and_non_app_releases() {
        let page = serde_json::json!([
            {"tag_name":"v0.1.0-alpha.9", "draft":false,"assets":[{"name":"latest-v2.json"}]},
            {"tag_name":"v0.1.0-alpha.10","draft":false,"assets":[{"name":"latest-v2.json"}]},
            {"tag_name":"v9.0.0","draft":true,"assets":[{"name":"latest-v2.json"}]},
            {"tag_name":"v8.0.0","draft":false,"assets":[]},
            {"tag_name":"v7.0.0/../x","draft":false,"assets":[{"name":"latest-v2.json"}]}
        ]);
        let mut latest = None;
        assert!(!latest_in_page(&serde_json::to_vec(&page).unwrap(), &mut latest).unwrap());
        assert_eq!(latest.as_ref().unwrap().0.to_string(), "0.1.0-alpha.10");
        for version in ["0.1.0-beta.1", "0.1.0-rc.1", "0.1.0"] {
            let page = serde_json::json!([{"tag_name":format!("v{version}"),"draft":false,"assets":[{"name":"latest-v2.json"}]}]);
            latest_in_page(&serde_json::to_vec(&page).unwrap(), &mut latest).unwrap();
            assert_eq!(latest.as_ref().unwrap().0.to_string(), version);
        }
        assert!(latest_in_page(b"{}", &mut latest).is_err());
    }
}
