use std::io::Read;

use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const FILENAMES: [&str; 2] = ["latest-v2.json", "latest.json"];
pub const RELEASES: &str = "https://github.com/ohne-b/crosshair-rs/releases/";

pub fn stable_endpoint(filename: &str) -> String {
    format!("{RELEASES}latest/download/{filename}")
}

#[cfg(windows)]
pub const PACKAGE_NAME: &str = "OhneB.crosshair-rs";
#[cfg(target_os = "linux")]
pub const PACKAGE_NAME: &str = "crosshair-rs";
pub const MAX_MANIFEST: u64 = 64 * 1024;
pub const MAX_PACKAGE: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Manifest {
    #[serde(rename = "schemaVersion")]
    pub schema_version: u32,
    pub version: String,
    pub notes: String,
    pub pub_date: String,
    pub platforms: Platforms,
}

#[cfg(windows)]
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Platforms {
    #[serde(rename = "windows-x86_64-nsis")]
    pub windows: Artifact,
}

// Retain only the installed format, including when forwarding metadata to pkexec.
#[cfg(target_os = "linux")]
#[derive(Clone, Debug, Serialize)]
pub enum Platforms {
    #[serde(rename = "linux-x86_64-deb")]
    Deb(Artifact),
    #[serde(rename = "linux-x86_64-appimage")]
    AppImage(Artifact),
}

#[cfg(target_os = "linux")]
impl<'de> Deserialize<'de> for Platforms {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::select(deserializer, super::package::is_deb())
    }
}

#[cfg(target_os = "linux")]
impl Platforms {
    fn select<'de, D: serde::Deserializer<'de>>(
        deserializer: D,
        deb: bool,
    ) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Debian {
            #[serde(rename = "linux-x86_64-deb")]
            artifact: Artifact,
        }
        #[derive(Deserialize)]
        struct AppImage {
            #[serde(rename = "linux-x86_64-appimage")]
            artifact: Artifact,
        }
        if deb {
            Ok(Self::Deb(Debian::deserialize(deserializer)?.artifact))
        } else {
            Ok(Self::AppImage(
                AppImage::deserialize(deserializer)?.artifact,
            ))
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Artifact {
    pub url: String,
    pub signature: String,
}

impl Manifest {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() as u64 <= MAX_MANIFEST,
            "Update metadata exceeds 64 KiB"
        );
        let value: Self = serde_json::from_slice(bytes).context("Invalid update metadata")?;
        value.validate()?;
        Ok(value)
    }

    pub fn validate(&self) -> Result<Version> {
        ensure!(
            self.schema_version == 2,
            "Unsupported update metadata version"
        );
        let version = release_version(&self.version)?;
        ensure!(
            self.notes
                == format!(
                    "[Check release notes on GitHub]({RELEASES}tag/v{})",
                    self.version
                ),
            "Unexpected release notes link"
        );
        ensure!(valid_date(&self.pub_date), "Invalid release date");
        #[cfg(windows)]
        self.validate_artifact(self.artifact(), "windows-x64-setup.exe", "desktop")?;
        #[cfg(target_os = "linux")]
        match &self.platforms {
            Platforms::Deb(artifact) => {
                self.validate_artifact(artifact, "linux-x64.deb", "linux-x86_64-deb")?
            }
            Platforms::AppImage(artifact) => {
                self.validate_artifact(artifact, "linux-x64.AppImage", "linux-x86_64-appimage")?
            }
        }
        Ok(version)
    }

    fn validate_artifact(&self, artifact: &Artifact, suffix: &str, domain: &str) -> Result<()> {
        ensure!(
            artifact.url
                == format!(
                    "{RELEASES}download/v{0}/crosshair-rs-{0}-{suffix}",
                    self.version
                ),
            "Unexpected desktop installer URL"
        );
        ensure!(
            artifact.signature.len() <= 4096,
            "Signature exceeds its limit"
        );
        ensure!(
            signature(&artifact.signature)?.trusted_comment()
                == format!("{domain}:{}", self.version),
            "Signature does not authenticate this installer and version"
        );
        Ok(())
    }

    pub fn artifact(&self) -> &Artifact {
        #[cfg(windows)]
        {
            &self.platforms.windows
        }
        #[cfg(target_os = "linux")]
        match &self.platforms {
            Platforms::Deb(artifact) | Platforms::AppImage(artifact) => artifact,
        }
    }
}

pub fn release_version(value: &str) -> Result<Version> {
    ensure!(value.len() <= 128, "Version exceeds its limit");
    let version = Version::parse(value).context("Invalid release version")?;
    ensure!(
        version.build.is_empty() && version.to_string() == value,
        "Release versions must be canonical and cannot include build metadata"
    );
    ensure!(
        [version.major, version.minor, version.patch]
            .into_iter()
            .all(|part| part <= u16::MAX as u64),
        "Version exceeds Windows package limits"
    );
    if !version.pre.is_empty() {
        let (stage, number) = version
            .pre
            .as_str()
            .split_once('.')
            .context("Expected alpha.N, beta.N or rc.N")?;
        let number: u16 = number.parse().context("Invalid prerelease number")?;
        ensure!(
            matches!(stage, "alpha" | "beta" | "rc") && number < 20000,
            "Unsupported prerelease version"
        );
    }
    Ok(version)
}

#[cfg(windows)]
pub fn mapped_version(version: &Version) -> u64 {
    let revision = if version.pre.is_empty() {
        65535
    } else {
        let (stage, number) = version
            .pre
            .as_str()
            .split_once('.')
            .expect("validated release version");
        let offset = match stage {
            "alpha" => 0,
            "beta" => 20000,
            "rc" => 40000,
            _ => unreachable!("validated release stage"),
        };
        offset + number.parse::<u64>().expect("validated release number")
    };
    (version.major << 48) | (version.minor << 32) | (version.patch << 16) | revision
}

#[cfg(all(test, windows))]
pub fn product_version(package: u64) -> String {
    let base = format!(
        "{}.{}.{}",
        package >> 48,
        (package >> 32) & 65535,
        (package >> 16) & 65535
    );
    let revision = package & 65535;
    match revision {
        0..20000 => format!("{base}-alpha.{revision}"),
        20000..40000 => format!("{base}-beta.{}", revision - 20000),
        40000..60000 => format!("{base}-rc.{}", revision - 40000),
        _ => base,
    }
}

pub fn public_key() -> Result<PublicKey> {
    let encoded = option_env!("CROSSHAIR_UPDATE_PUBLIC_KEY")
        .filter(|key| !key.is_empty())
        .context(
            "Updates are not configured in this build: the release verification key is missing",
        )?;
    PublicKey::from_base64(encoded)
        .context("This build contains an invalid update verification key")
}

#[cfg(windows)]
pub fn publisher() -> Result<&'static str> {
    option_env!("CROSSHAIR_PACKAGE_PUBLISHER")
        .filter(|value| !value.is_empty())
        .context("Updates are not configured in this build: the Windows publisher is missing")
}

fn signature(encoded: &str) -> Result<Signature> {
    let decoded = STANDARD
        .decode(encoded)
        .context("Invalid update signature encoding")?;
    Signature::decode(std::str::from_utf8(&decoded)?).context("Invalid Minisign signature")
}

pub fn verify_setup(
    reader: &mut impl Read,
    manifest: &Manifest,
    key: &PublicKey,
    cancelled: impl FnMut() -> Result<()>,
) -> Result<(u64, String)> {
    manifest.validate()?;
    let signature = signature(&manifest.artifact().signature)?;
    verify_payload(reader, &signature, key, cancelled)
}

fn verify_payload(
    reader: &mut impl Read,
    signature: &Signature,
    key: &PublicKey,
    mut cancelled: impl FnMut() -> Result<()>,
) -> Result<(u64, String)> {
    // Release signatures must use Minisign's prehashed mode. This verifier
    // authenticates both the streamed bytes and the trusted version comment.
    let mut verifier = key
        .verify_stream(signature)
        .context("The release requires a prehashed Minisign signature")?;
    let mut hash = Sha256::new();
    let mut size = 0_u64;
    let mut buffer = [0; 64 * 1024];
    loop {
        cancelled()?;
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        size = size
            .checked_add(count as u64)
            .context("Package size overflow")?;
        ensure!(size <= MAX_PACKAGE, "Update package exceeds 512 MiB");
        verifier.update(&buffer[..count]);
        hash.update(&buffer[..count]);
    }
    ensure!(size > 0, "Update package is empty");
    verifier
        .finalize()
        .context("The update's Minisign signature is not valid")?;
    Ok((size, format!("{:x}", hash.finalize())))
}

fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 20
        || !bytes.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            10 => *c == b'T',
            13 | 16 => *c == b':',
            19 => *c == b'Z',
            _ => c.is_ascii_digit(),
        })
    {
        return false;
    }
    let year: u32 = value[..4].parse().unwrap();
    let month: usize = value[5..7].parse().unwrap();
    let day: u32 = value[8..10].parse().unwrap();
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let lengths = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    (1..=12).contains(&month)
        && day > 0
        && day <= lengths[month - 1]
        && &value[11..13] <= "23"
        && &value[14..16] <= "59"
        && &value[17..19] <= "59"
}

/// Only these constant hosts ever reach the HTTP client. Paths are kept separate from
/// hosts so URI normalization cannot turn untrusted path text into an origin.
pub fn request_target(url: &str, initial: &str, redirect: bool) -> Result<(&'static str, String)> {
    ensure!(
        url.len() <= 16 * 1024
            && url.is_ascii()
            && !url
                .bytes()
                .any(|b| b <= b' ' || b == 127 || b == b'\\' || b == b'#'),
        "Invalid update URL"
    );
    let stable = initial
        .strip_prefix(&format!("{RELEASES}latest/download/"))
        .filter(|file| FILENAMES.contains(file));
    if url == initial {
        if let Some(path) = super::discovery::api_target(initial) {
            ensure!(!redirect, "GitHub API redirects are not accepted");
            return Ok(("api.github.com", path));
        }
        let asset = initial
            .strip_prefix(&format!("{RELEASES}download/v"))
            .and_then(|path| path.split_once('/'))
            .is_some_and(|(version, file)| {
                #[cfg(windows)]
                let suffixes = ["windows-x64-setup.exe"];
                #[cfg(target_os = "linux")]
                let suffixes = ["linux-x64.AppImage", "linux-x64.deb"];
                release_version(version).is_ok()
                    && (FILENAMES.contains(&file)
                        || suffixes
                            .iter()
                            .any(|suffix| file == format!("crosshair-rs-{version}-{suffix}")))
            });
        ensure!(
            stable.is_some() || asset,
            "Unexpected initial update origin"
        );
        return Ok(("github.com", url["https://github.com".len()..].into()));
    }
    ensure!(redirect, "Unexpected update URL");
    ensure!(
        super::discovery::api_target(initial).is_none(),
        "GitHub API redirects are not accepted"
    );
    if let Some(filename) = stable
        && let Some(path) = url.strip_prefix(&format!("{RELEASES}download/v"))
    {
        let tag = path
            .strip_suffix(&format!("/{filename}"))
            .context("Unexpected metadata redirect")?;
        release_version(tag)?;
        return Ok(("github.com", url["https://github.com".len()..].into()));
    }
    for host in [
        "release-assets.githubusercontent.com",
        "objects.githubusercontent.com",
    ] {
        if let Some(path) =
            url.strip_prefix(&format!("https://{host}/github-production-release-asset/"))
        {
            ensure!(!path.is_empty(), "Empty GitHub release redirect");
            return Ok((host, format!("/github-production-release-asset/{path}")));
        }
    }
    anyhow::bail!("Update redirected outside the allowed GitHub asset origins")
}

#[test]
fn metadata_redirects_keep_the_requested_filename() {
    for name in FILENAMES {
        let endpoint = stable_endpoint(name);
        assert!(request_target(&endpoint, &endpoint, false).is_ok());
        for target in ["latest-v2.json", "latest.json", "other.json"] {
            let url = format!("{RELEASES}download/v1.2.3/{target}");
            assert_eq!(
                request_target(&url, &endpoint, true).is_ok(),
                target == name
            );
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
pub(super) mod tests {
    use super::*;

    // Minisign 0.12 public test fixtures. The test signing key was discarded.
    const KEY: &str = "RWSihv50s/1mC4cWSehfzBEc0/yyih2ZuzYwuQxd1UAmGQbrJn7zBGbJ";
    const DEB: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IGNyb3NzaGFpci1ycyB0ZXN0IGZpeHR1cmUNClJVU2lodjUwcy8xbUMxLzVMVWNCV1VTWUt5bHN0VlJwZkR5MVlWSmRzZndLZlhHR0pTemhYTnNaeG44cGtRV1p0a3BHckNLMERWazRob0VWR0pQTTFOOG5HYjZHUnFHR2t3QT0NCnRydXN0ZWQgY29tbWVudDogbGludXgteDg2XzY0LWRlYjoxLjIuMw0KVjFtTG5SclZ3TncvbHlCZjloVkxKOWxtOHhDZUNBd0dqeDZ3Y3l4VlgrTi9BQjlwZUdmMjRUdENmWGFwa2U2Q0lSQ2VVSGNjTFZMdDRzZWRTejFQQ3c9PQ0K";
    const IMAGE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IGNyb3NzaGFpci1ycyB0ZXN0IGZpeHR1cmUNClJVU2lodjUwcy8xbUM0MFJlTHJya1ZRRHZrbjFYZmkzd2Q2UWc0Z0thdjF3Z1d3aVlGTVhEc09teGZwd09TalUyOE1vOEZWWXNsVnNRYjhuK0lWejlSWkZMSG14cGx0cUZRST0NCnRydXN0ZWQgY29tbWVudDogbGludXgteDg2XzY0LWFwcGltYWdlOjEuMi4zDQprL1FkWWtuWlJLeUxlUDhRV2RMZFVzYkYrb0I0bjFuK0EzVmlEVzZLbUdyZm9jWHNBUzhNb0c3U2NVZENnWks4UjFlbnhkRkZmM3pWV0ZpVE1XUkhEdz09DQo=";

    pub(in crate::updates) fn release() -> Manifest {
        let artifact = Artifact {
            url: format!("{RELEASES}download/v1.2.3/crosshair-rs-1.2.3-linux-x64.AppImage"),
            signature: IMAGE.into(),
        };
        Manifest {
            schema_version: 2,
            version: "1.2.3".into(),
            notes: format!("[Check release notes on GitHub]({RELEASES}tag/v1.2.3)"),
            pub_date: "2026-12-01T10:00:00Z".into(),
            platforms: Platforms::AppImage(artifact),
        }
    }

    #[test]
    fn linux_reads_only_the_installed_package_and_preserves_it_for_handoff() {
        let deb = "linux-x86_64-deb";
        let image = "linux-x86_64-appimage";
        let mut metadata = serde_json::to_value(release()).unwrap();
        metadata["extra"] = true.into();
        metadata["platforms"][deb] = serde_json::json!({
            "url": format!("{RELEASES}download/v1.2.3/crosshair-rs-1.2.3-linux-x64.deb"),
            "signature": DEB,
        });
        metadata["platforms"]["future-platform"] = true.into();
        Manifest::parse(&serde_json::to_vec(&metadata).unwrap()).unwrap();
        for (target, other) in [(deb, image), (image, deb)] {
            let mut platforms = metadata["platforms"].clone();
            platforms[target]["size"] = 42.into();
            platforms[other] = false.into();
            let select = |value| Platforms::select(value, target == deb);
            let mut update = release();
            update.platforms = select(platforms.clone()).unwrap();
            update.validate().unwrap();
            let forwarded = serde_json::to_value(&update.platforms).unwrap();
            assert_eq!(forwarded.as_object().unwrap().len(), 1);
            assert_eq!(forwarded[target], metadata["platforms"][target]);
            select(forwarded).unwrap();
            platforms[target]["signature"] = metadata["platforms"][other]["signature"].clone();
            update.platforms = select(platforms.clone()).unwrap();
            assert!(update.validate().is_err());
            platforms.as_object_mut().unwrap().remove(target);
            assert!(select(platforms).is_err());
        }
    }

    #[test]
    fn linux_rejects_duplicate_installed_package_entries() {
        for (deb, name) in [(true, "linux-x86_64-deb"), (false, "linux-x86_64-appimage")] {
            let artifact = r#"{"url":"url","signature":"signature"}"#;
            let one = format!(r#""{name}":{artifact}"#);
            let duplicate = format!("{{{one},{one}}}");
            assert!(
                Platforms::select(&mut serde_json::Deserializer::from_str(&duplicate), deb)
                    .is_err()
            );
        }
    }

    #[test]
    fn linux_signatures_authenticate_the_payload() {
        let key = PublicKey::from_base64(KEY).unwrap();
        for (domain, encoded) in [("linux-x86_64-deb", DEB), ("linux-x86_64-appimage", IMAGE)] {
            let sig = signature(encoded).unwrap();
            let data = format!("{domain} test");
            verify_payload(&mut data.as_bytes(), &sig, &key, || Ok(())).unwrap();
            assert!(verify_payload(&mut b"changed".as_slice(), &sig, &key, || Ok(())).is_err());
        }
    }
}
