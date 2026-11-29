use std::{sync::Arc, time::Duration};

use anyhow::{Result, ensure};
use serde::Deserialize;
use serenity::all::*;

const TITLE: &str = "## Download crosshair-rs";
const BANNER: &str = "crosshair-downloads-v2.png";
const REPO: &str = "https://github.com/ohne-b/crosshair-rs/releases/download";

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

impl Release {
    fn installer(&self) -> Option<&Asset> {
        let version = self.tag_name.strip_prefix('v')?;
        if self.draft
            || !version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
        {
            return None;
        }
        let name = format!("crosshair-rs-{version}-windows-x64-setup.exe");
        let url = format!("{REPO}/{}/{name}", self.tag_name);
        self.assets
            .iter()
            .find(|a| a.state == "uploaded" && a.name == name && a.browser_download_url == url)
    }
}

async fn releases(client: &reqwest::Client) -> Result<[Option<Release>; 2]> {
    let mut latest: [Option<Release>; 2] = [None, None];
    for page in 1.. {
        let releases: Vec<Release> = client
            .get("https://api.github.com/repos/ohne-b/crosshair-rs/releases")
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
                && release.installer().is_some()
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

fn buttons(latest: &[Option<Release>; 2]) -> Vec<CreateButton> {
    ["Latest stable", "Latest prerelease"]
        .into_iter()
        .zip(latest)
        .take(if latest[1].is_some() { 2 } else { 1 })
        .map(|(label, release)| {
            match release
                .as_ref()
                .and_then(|r| Some((&r.tag_name, r.installer()?)))
            {
                Some((tag, asset)) => CreateButton::new_link(&asset.browser_download_url)
                    .label(format!("{label} · {tag}")),
                None => CreateButton::new(label)
                    .label(format!("{label} · unavailable"))
                    .disabled(true),
            }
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
    let latest = releases(client).await?;
    let buttons = buttons(&latest);
    let content = format!("{TITLE}\nDownload the Windows x64 installer below.");
    let components = vec![CreateActionRow::Buttons(buttons)];
    let banner = || -> Result<CreateAttachment> {
        let stable = latest[0]
            .as_ref()
            .map_or("Unavailable", |r| r.tag_name.as_str());
        let pre = latest[1].as_ref().map(|r| r.tag_name.as_str());
        let description = format!(
            "Windows x64. Stable {stable}.{}",
            pre.map_or(String::new(), |v| format!(" Prerelease {v}."))
        );
        Ok(CreateAttachment::bytes(render_banner(stable, pre)?, BANNER).description(description))
    };
    let mut query = GetMessages::new().limit(100);
    loop {
        let messages = id.messages(http, query).await?;
        if let Some(message) = messages
            .iter()
            .find(|m| m.author.id == bot && m.content.lines().next() == Some(TITLE))
        {
            let has_banner = message.attachments.iter().any(|a| a.filename == BANNER);
            let matches =
                serde_json::to_value(&components)? == serde_json::to_value(&message.components)?;
            if !matches || message.content != content || !has_banner {
                let mut edit = EditMessage::new().content(content).components(components);
                if !has_banner || !matches {
                    edit = edit.attachments(EditAttachments::new().add(banner()?));
                }
                id.edit_message(http, message.id, edit).await?;
            }
            return Ok(());
        }
        if messages.len() < 100 {
            break;
        }
        query = GetMessages::new()
            .limit(100)
            .before(messages.last().unwrap().id);
    }
    id.send_message(
        http,
        CreateMessage::new()
            .content(content)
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
            browser_download_url: format!("{REPO}/v1.0-rc.1/{name}"),
        }],
    };
    assert!(release.installer().is_some());
    release.assets[0].browser_download_url = "https://example.org/file".into();
    assert!(release.installer().is_none());
}
fn render_banner(stable: &str, prerelease: Option<&str>) -> Result<Vec<u8>> {
    use resvg::{tiny_skia, usvg};
    let logo = include_str!("logo.svg")
        .replacen("<svg ", "<svg x='36' y='26' ", 1)
        .replace("height=\"1024\" width=\"1024\"", "height='66' width='66'");
    // Release tags have already passed the installer filename character check.
    let pre_column = prerelease.map_or(String::new(), |v| format!(r##"<text x="490" y="157" font-size="22" fill="#ff9954">Latest prerelease</text><text x="490" y="209" font-weight="700" font-size="{}">{v}</text>"##, (410 / v.len().max(1)).min(40)));
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="960" height="244">
        <rect width="960" height="244" fill="#141619"/>{logo}
        <g font-family="Manrope" fill="#fafafa">
        <text x="120" y="70" font-size="38" font-weight="700">crosshair-rs</text>
        <text x="916" y="64" text-anchor="end" font-size="21" fill="#afb3ba">Windows x64</text>
        <path d="M40 110H920" stroke="#383b40"/>
        <g font-size="22" fill="#ff9954"><text x="44" y="157">Latest stable</text>
        </g>
        <g font-weight="700"><text x="44" y="209" font-size="{stable_size}">{stable}</text>
        </g>{pre_column}</g></svg>"##,
        stable_size = (410 / stable.len().max(1)).min(40),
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
    let png = render_banner("v0.5.0", None).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    assert_ne!(png, render_banner("v0.5.0", Some("v0.6.0-rc.1")).unwrap());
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
