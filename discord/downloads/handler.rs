use std::{sync::Arc, time::Duration};

use anyhow::{Result, ensure};
use serde::Deserialize;
use serenity::all::*;

struct Product {
    name: &'static str,
    logo: &'static str,
    accent: &'static str,
    banner: &'static str,
}

const CLIPP: Product = Product {
    name: "clipp-rs",
    logo: include_str!("clipp.svg"),
    accent: "#30a46c",
    banner: "clipp-downloads-v1.png",
};
const CROSSHAIR: Product = Product {
    name: "crosshair-rs",
    logo: include_str!("logo.svg"),
    accent: "#f97316",
    banner: "crosshair-downloads-v4.png",
};

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    published_at: Option<String>,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    browser_download_url: String,
}

const WINDOWS: &str = "windows-x64-setup.exe";
const LINUX: [(&str, &str); 2] = [
    ("AppImage", "linux-x64.AppImage"),
    ("Debian", "linux-x64.deb"),
];

impl Release {
    fn installer(&self, product: &Product, suffix: &str) -> Option<&Asset> {
        let version = self.tag_name.strip_prefix('v')?;
        if self.draft
            || !version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
        {
            return None;
        }
        let repo = product.name;
        let name = format!("{repo}-{version}-{suffix}");
        let url = format!(
            "https://github.com/ohne-b/{repo}/releases/download/{}/{name}",
            self.tag_name
        );
        self.assets
            .iter()
            .find(|a| a.state == "uploaded" && a.name == name && a.browser_download_url == url)
    }
}

async fn releases(client: &reqwest::Client, product: &Product) -> Result<[Option<Release>; 2]> {
    let mut latest: [Option<Release>; 2] = [None, None];
    for page in 1.. {
        let releases: Vec<Release> = client
            .get(format!(
                "https://api.github.com/repos/ohne-b/{}/releases",
                product.name
            ))
            .header("User-Agent", "crosshair-rs-community-bot")
            .query(&[("per_page", 100), ("page", page)])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let last_page = releases.len() < 100;
        for release in releases {
            let slot = &mut latest[usize::from(release.prerelease)];
            if release.published_at.is_some()
                && release.installer(product, WINDOWS).is_some()
                && slot
                    .as_ref()
                    .is_none_or(|old| release.published_at > old.published_at)
            {
                *slot = Some(release);
            }
        }
        if last_page {
            break;
        }
    }
    let stable = latest[0].as_ref().map(|r| r.tag_name.as_str());
    if latest[1]
        .as_ref()
        .is_some_and(|r| !newer_prerelease(&r.tag_name, stable))
    {
        latest[1] = None;
    }
    Ok(latest)
}

fn newer_prerelease(tag: &str, stable: Option<&str>) -> bool {
    let parse = |tag: &str| semver::Version::parse(tag.trim_start_matches('v')).ok();
    parse(tag).is_some_and(|pre| {
        stable.is_none_or(|s| parse(s).is_some_and(|v| pre.cmp_precedence(&v).is_gt()))
    })
}

fn download_rows(product: &Product, latest: &[Option<Release>; 2]) -> Vec<CreateActionRow> {
    latest
        .iter()
        .flatten()
        .filter_map(|release| {
            let windows = release.installer(product, WINDOWS)?;
            let channel = if release.prerelease {
                "prerelease"
            } else {
                "stable"
            };
            let mut buttons = Vec::new();
            if product.name == CROSSHAIR.name {
                for (label, suffix) in LINUX {
                    if let Some(asset) = release.installer(product, suffix) {
                        buttons.push(
                            CreateButton::new_link(&asset.browser_download_url)
                                .label(format!("{label} {channel}")),
                        );
                    }
                }
            }
            let label = if buttons.is_empty() {
                "Download"
            } else {
                "Windows"
            };
            buttons.insert(
                0,
                CreateButton::new_link(&windows.browser_download_url)
                    .label(format!("{label} {channel}")),
            );
            Some(CreateActionRow::Buttons(buttons))
        })
        .collect()
}

async fn sync(
    http: &Http,
    client: &reqwest::Client,
    guild: GuildId,
    id: ChannelId,
    bot: UserId,
) -> Result<()> {
    let channel = id
        .to_channel(http)
        .await?
        .guild()
        .ok_or_else(|| anyhow::anyhow!("expected a server channel"))?;
    ensure!(
        channel.guild_id == guild && channel.kind == ChannelType::Text,
        "expected a text channel in the configured server"
    );
    let permissions = guild
        .to_partial_guild(http)
        .await?
        .user_permissions_in(&channel, &guild.member(http, bot).await?);
    ensure!(
        permissions.contains(
            Permissions::VIEW_CHANNEL
                | Permissions::READ_MESSAGE_HISTORY
                | Permissions::SEND_MESSAGES
                | Permissions::ATTACH_FILES
        ),
        "missing downloads channel permissions"
    );
    let mut existing = [None, None];
    let products = [&CLIPP, &CROSSHAIR];
    let titles = products.map(|p| format!("## Download {}", p.name));
    let mut query = GetMessages::new().limit(100);
    loop {
        let messages = id.messages(http, query).await?;
        let before = messages.last().map(|m| m.id);
        let last_page = messages.len() < 100;
        for message in messages.into_iter().filter(|m| m.author.id == bot) {
            if let Some(i) = titles
                .iter()
                .position(|t| message.content.lines().next() == Some(t.as_str()))
            {
                existing[i].get_or_insert(message);
            }
        }
        if last_page || existing.iter().all(Option::is_some) {
            break;
        }
        query = GetMessages::new().limit(100).before(before.unwrap());
    }
    let empty = existing.iter().all(Option::is_none);
    for ((product, title), message) in products.into_iter().zip(titles).zip(existing) {
        if let Err(error) = update_post(http, client, id, product, &title, message).await {
            eprintln!("Could not update {} downloads: {error}", product.name);
            // Preserve creation order if the first post could not be sent.
            if empty {
                break;
            }
        }
    }
    Ok(())
}

async fn update_post(
    http: &Http,
    client: &reqwest::Client,
    id: ChannelId,
    product: &Product,
    title: &str,
    message: Option<Message>,
) -> Result<()> {
    let latest = releases(client, product).await?;
    let components = download_rows(product, &latest);
    ensure!(!components.is_empty(), "no published Windows installer");
    let banner = || -> Result<CreateAttachment> {
        let stable = latest[0].as_ref().map(|r| r.tag_name.as_str());
        let pre = latest[1].as_ref().map(|r| r.tag_name.as_str());
        let mut description = format!("{} x64.", product.name);
        if let Some(v) = stable {
            description.push_str(&format!(" Stable {v}."));
        }
        if let Some(v) = pre {
            description.push_str(&format!(" Prerelease {v}."));
        }
        Ok(
            CreateAttachment::bytes(render_banner(product, stable, pre)?, product.banner)
                .description(description),
        )
    };
    if let Some(message) = message {
        let has_banner = message
            .attachments
            .iter()
            .any(|a| a.filename == product.banner);
        let matches =
            serde_json::to_value(&components)? == serde_json::to_value(&message.components)?;
        if !matches || message.content != title || !has_banner {
            let mut edit = EditMessage::new().content(title).components(components);
            if !has_banner || !matches {
                edit = edit.attachments(EditAttachments::new().add(banner()?));
            }
            id.edit_message(http, message.id, edit).await?;
        }
        return Ok(());
    }
    id.send_message(
        http,
        CreateMessage::new()
            .content(title)
            .components(components)
            .add_file(banner()?),
    )
    .await?;
    Ok(())
}

pub async fn run(
    http: Arc<Http>,
    client: reqwest::Client,
    guild: GuildId,
    channel: ChannelId,
    bot: UserId,
) {
    loop {
        if let Err(error) = sync(&http, &client, guild, channel, bot).await {
            eprintln!("Could not update downloads: {error}");
        }
        tokio::time::sleep(Duration::from_secs(300)).await;
    }
}

#[cfg(test)]
#[test]
fn installer_requires_the_published_repo_asset() {
    let name = "crosshair-rs-1.0-rc.1-windows-x64-setup.exe";
    let mut release = Release {
        tag_name: "v1.0-rc.1".into(),
        published_at: None,
        draft: false,
        prerelease: true,
        assets: vec![Asset {
            name: name.into(),
            state: "uploaded".into(),
            browser_download_url: format!(
                "https://github.com/ohne-b/crosshair-rs/releases/download/v1.0-rc.1/{name}"
            ),
        }],
    };
    assert!(release.installer(&CROSSHAIR, WINDOWS).is_some());
    for (_, suffix) in LINUX {
        let name = format!("crosshair-rs-1.0-rc.1-{suffix}");
        release.assets.push(Asset {
            browser_download_url: format!(
                "https://github.com/ohne-b/crosshair-rs/releases/download/v1.0-rc.1/{name}"
            ),
            state: "uploaded".into(),
            name,
        });
    }
    let mut latest = [None, Some(release)];
    let rows = serde_json::to_value(download_rows(&CROSSHAIR, &latest)).unwrap();
    let buttons = &rows[0]["components"];
    assert_eq!(buttons[0]["label"], "Windows prerelease");
    assert_eq!(buttons[1]["label"], "AppImage prerelease");
    assert_eq!(buttons[2]["label"], "Debian prerelease");
    let mut release = latest[1].take().unwrap();
    release.assets[0].browser_download_url = "https://example.org/file".into();
    assert!(release.installer(&CROSSHAIR, WINDOWS).is_none());
}
fn render_banner(
    product: &Product,
    stable: Option<&str>,
    prerelease: Option<&str>,
) -> Result<Vec<u8>> {
    use resvg::{tiny_skia, usvg};
    let logo = product
        .logo
        .replacen("<svg ", "<svg x='36' y='26' ", 1)
        .replace("height=\"1024\"", "height='66'")
        .replace("width=\"1024\"", "width='66'");
    let name = product.name;
    let accent = product.accent;
    let mut columns = String::new();
    let mut x = 44;
    for (label, version) in [("Latest stable", stable), ("Latest prerelease", prerelease)] {
        let Some(version) = version else { continue };
        let size = (410 / version.len().max(1)).min(40);
        columns.push_str(&format!(
            r##"<text x="{x}" y="157" font-size="22" fill="{accent}">{label}</text>
            <text x="{x}" y="209" font-weight="700" font-size="{size}">{version}</text>"##
        ));
        x = 490;
    }
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="960" height="244">
        <rect width="960" height="244" fill="#141619"/>{logo}
        <g font-family="Manrope" fill="#f1f1ef">
        <text x="120" y="70" font-size="38" font-weight="700">{name}</text>
        <text x="916" y="64" text-anchor="end" font-size="21" fill="#a3a5a8">x64</text>
        <path d="M40 110H920" stroke="#383b40"/>
        {columns}</g></svg>"##,
    );
    let mut options = usvg::Options::default();
    options
        .fontdb_mut()
        .load_font_data(include_bytes!("../assets/Manrope.ttf").to_vec());
    let tree = usvg::Tree::from_str(&svg, &options)?;
    let size = tree.size().to_int_size();
    let mut pixels = tiny_skia::Pixmap::new(size.width(), size.height()).unwrap();
    resvg::render(
        &tree,
        tiny_skia::Transform::identity(),
        &mut pixels.as_mut(),
    );
    Ok(pixels.encode_png()?)
}

#[cfg(test)]
#[test]
fn renders_release_banner() {
    let png = render_banner(&CROSSHAIR, Some("v0.5.0"), None).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    assert_ne!(
        png,
        render_banner(&CROSSHAIR, Some("v0.5.0"), Some("v0.6.0-rc.1")).unwrap()
    );
    if let Some(path) = std::env::var_os("DOWNLOADS_BANNER_PREVIEW") {
        std::fs::write(path, png).unwrap();
    }
}

#[cfg(test)]
#[test]
fn prerelease_must_lead_stable() {
    assert!(!newer_prerelease("v0.5.0-rc.3", Some("v0.5.0")));
    assert!(!newer_prerelease("v0.5.0+build", Some("v0.5.0")));
    assert!(newer_prerelease("v0.10.0-rc.1", Some("v0.9.0")));
}

#[cfg(test)]
#[test]
fn clipp_alpha_has_only_a_prerelease_button() {
    let name = "clipp-rs-0.1.0-alpha.5-windows-x64-setup.exe";
    let release = Release {
        tag_name: "v0.1.0-alpha.5".into(),
        published_at: None,
        draft: false,
        prerelease: true,
        assets: vec![Asset {
            name: name.into(),
            state: "uploaded".into(),
            browser_download_url: format!(
                "https://github.com/ohne-b/clipp-rs/releases/download/v0.1.0-alpha.5/{name}"
            ),
        }],
    };
    assert!(release.installer(&CROSSHAIR, WINDOWS).is_none());
    let row = download_rows(&CLIPP, &[None, Some(release)]);
    assert_eq!(row.len(), 1);
    assert_eq!(
        serde_json::to_value(row).unwrap()[0]["components"][0]["label"],
        "Download prerelease"
    );
    let png = render_banner(&CLIPP, None, Some("v0.1.0-alpha.5")).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
}
