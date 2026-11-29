use std::{sync::Arc, time::Duration};

use anyhow::{Result, ensure};
use serde::Deserialize;
use serenity::all::*;

const TITLE: &str = "## Download crosshair-rs";
const BANNER: &str = "crosshair-downloads-v1.png";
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

async fn buttons(client: &reqwest::Client) -> Result<Vec<CreateButton>> {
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
    Ok(["Latest stable", "Latest prerelease"]
        .into_iter()
        .zip(latest)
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
        .collect())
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
    let buttons = buttons(client).await?;
    let content = format!(
        "{TITLE}\nChoose **stable** for everyday use or **prerelease** to try an early build. Both buttons download the Windows x64 installer."
    );
    let components = vec![CreateActionRow::Buttons(buttons)];
    let banner = || {
        CreateAttachment::bytes(include_bytes!("downloads.png").as_slice(), BANNER)
            .description("crosshair-rs downloads for Windows x64")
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
                if !has_banner {
                    edit = edit.attachments(EditAttachments::new().add(banner()));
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
            .add_file(banner()),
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
