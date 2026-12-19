use anyhow::{Context as _, Result, bail, ensure};
use serenity::all::*;
use tokio::sync::Semaphore;

pub const TRY: &str = "showcase:try";

fn launch_link(url: &str, channel: ChannelId, id: AttachmentId, filename: &str) -> Option<String> {
    let prefix = format!("https://cdn.discordapp.com/attachments/{channel}/{id}/{filename}?");
    let query = url.strip_prefix(&prefix)?;
    if !filename.ends_with(".json")
        || !filename
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'))
        || !query.starts_with("ex=")
        || !query
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'=' | b'&'))
    {
        return None;
    }
    let link = format!("https://ohne-b.github.io/crosshair-rs/try.html#{url}");
    (link.len() <= 512).then_some(link)
}

pub async fn open(ctx: &Context, click: &ComponentInteraction) -> Result<()> {
    click.defer_ephemeral(&ctx.http).await?;
    // Bypass cached messages so Discord renews the signed CDN URL.
    let link = ctx
        .http
        .get_message(click.channel_id, click.message.id)
        .await
        .ok()
        .filter(|m| {
            m.author.id == click.message.author.id
                && m.channel_id == click.channel_id
                && m.id == click.message.id
        })
        .and_then(|m| {
            m.attachments
                .iter()
                .find_map(|file| launch_link(&file.url, m.channel_id, file.id, &file.filename))
        });
    let reply = EditInteractionResponse::new();
    let reply = match link {
        Some(url) => reply.components(vec![CreateActionRow::Buttons(vec![
            CreateButton::new_link(url).label("Open Crosshair-RS"),
        ])]),
        None => reply
            .content("Could not open this preset. Download the JSON file from the post instead."),
    };
    click.edit_response(&ctx.http, reply).await?;
    Ok(())
}

#[test]
fn private_link_binds_the_attachment_and_fits_a_button() {
    let link = |url: &str| {
        launch_link(
            url,
            ChannelId::new(1),
            AttachmentId::new(2),
            "a-shared-b.json",
        )
    };
    let url = format!(
        "https://cdn.discordapp.com/attachments/1/2/a-shared-b.json?ex=65d903de&is=65c68ede&hm={}&",
        "b".repeat(64)
    );
    assert!(link(&url).unwrap().ends_with(&format!("#{url}")));
    assert!(link(&url.replace("/1/", "/3/")).is_none());
    assert!(link(&url.replace(".com/", ".com.evil/")).is_none());
    assert!(link(&format!("{url}{}", "a".repeat(512))).is_none());
}

pub fn command() -> CreateCommand {
    CreateCommand::new("showcase")
        .description("Share a preset JSON file or a CS2 or VALORANT crosshair code.")
        .add_option(CreateCommandOption::new(
            CommandOptionType::Attachment,
            "preset",
            "One crosshair-rs preset (.json)",
        ))
        .add_option(
            CreateCommandOption::new(
                CommandOptionType::String,
                "code",
                "Paste a CS2 or VALORANT crosshair code",
            )
            .min_length(1)
            .max_length(3500),
        )
}

pub async fn handle(
    ctx: &Context,
    cmd: &CommandInteraction,
    channel: ChannelId,
    http: &reqwest::Client,
    slot: &Semaphore,
) -> Result<()> {
    cmd.defer_ephemeral(&ctx.http).await?;
    let reply = if cmd.channel_id != channel {
        format!("Use /showcase in <#{channel}>.")
    } else if let Ok(_permit) = slot.try_acquire() {
        publish(ctx, cmd, http)
            .await
            .unwrap_or_else(|error| error.to_string())
    } else {
        "Another preset is rendering. Try again in a moment.".to_owned()
    };
    cmd.edit_response(
        &ctx.http,
        EditInteractionResponse::new()
            .content(reply)
            .allowed_mentions(CreateAllowedMentions::new()),
    )
    .await?;
    Ok(())
}

async fn publish(
    ctx: &Context,
    cmd: &CommandInteraction,
    http: &reqwest::Client,
) -> Result<String> {
    let limit = cmd.attachment_size_limit.min(16 * 1024 * 1024) as usize;
    let options = cmd.data.options();
    ensure!(
        options.len() == 1,
        "Choose either a preset file or a game code."
    );
    let (is_code, data) = match (&options[0].value, options[0].name) {
        (ResolvedValue::Attachment(file), "preset") => {
            ensure!(
                file.filename.to_ascii_lowercase().ends_with(".json"),
                "Choose a .json preset export."
            );
            ensure!(
                file.size as usize <= limit,
                "That file exceeds the showcase upload limit."
            );
            let bytes = crate::cdn_bytes(http, &file.url, limit)
                .await
                .context("Could not download the preset. Try attaching it again.")?;
            (false, bytes)
        }
        (ResolvedValue::String(code), "code") => {
            let code = code.trim();
            ensure!(
                !code.is_empty()
                    && code.len() <= 3500
                    && code.is_ascii()
                    && !code.contains(['`', '\n', '\r']),
                "Enter one valid CS2 or VALORANT code."
            );
            (true, code.as_bytes().to_vec())
        }
        _ => bail!("Choose either a preset file or a game code."),
    };
    let author = cmd
        .member
        .as_ref()
        .map_or_else(|| cmd.user.display_name(), |m| m.display_name());
    let (filename, png, codes, generated) = match render(author, &cmd.user.name, is_code, &data)
        .await
        .context("The preview worker is unavailable. Try again shortly.")?
    {
        WorkerReply::Preview(filename, png, codes, generated) => (filename, png, codes, generated),
        WorkerReply::Rejected(message) => bail!("{message}"),
    };
    ensure!(
        png.len() <= cmd.attachment_size_limit as usize,
        "The preview exceeds Discord's upload limit."
    );
    let json = generated.unwrap_or(data);
    ensure!(
        json.len() <= limit,
        "The preset exceeds Discord's upload limit."
    );
    let form = showcase_upload(filename, png, json, codes)?;
    let channel = cmd.channel_id;
    let uncertain = "Could not confirm the post. Check the showcase channel before trying again.";
    let response = http
        .post(format!(
            "https://discord.com/api/v10/channels/{channel_id}/messages",
            channel_id = channel.get()
        ))
        .header(reqwest::header::AUTHORIZATION, ctx.http.token())
        .header(
            reqwest::header::USER_AGENT,
            "DiscordBot (https://github.com/ohne-b/crosshair-rs, 0.1.0)",
        )
        .timeout(std::time::Duration::from_secs(35))
        .multipart(form)
        .send()
        .await
        .context(uncertain)?;
    if response.status().is_client_error() {
        let status = response.status();
        let body = response
            .json::<serde_json::Value>()
            .await
            .unwrap_or_default();
        let code = body["code"].as_u64().unwrap_or_default();
        eprintln!("Discord rejected showcase upload: {status}, code {code}");
        match status.as_u16() {
            403 => bail!("The bot needs permission to send messages and attach files here."),
            413 => bail!("The showcase upload is too large for Discord."),
            429 => bail!("Discord is rate limiting uploads. Try again shortly."),
            _ => bail!(
                "Discord rejected the showcase upload (HTTP {}, code {code}).",
                status.as_u16()
            ),
        }
    }
    #[derive(serde::Deserialize)]
    struct Posted {
        id: MessageId,
    }
    let message = response
        .error_for_status()
        .context(uncertain)?
        .json::<Posted>()
        .await
        .context(uncertain)?;
    Ok(format!(
        "Published your preset: {}",
        message.id.link(channel, cmd.guild_id)
    ))
}

// Serenity's raw send_message leaves both attachment IDs at zero for custom payloads.
fn showcase_upload(
    filename: String,
    png: Vec<u8>,
    json: Vec<u8>,
    codes: [Option<String>; 2],
) -> Result<reqwest::multipart::Form> {
    use reqwest::multipart::{Form, Part};
    let payload = showcase_message(&filename, codes);
    Ok(Form::new()
        .text("payload_json", payload.to_string())
        .part(
            "files[0]",
            Part::bytes(png)
                .file_name("showcase.png")
                .mime_str("image/png")?,
        )
        .part(
            "files[1]",
            Part::bytes(json)
                .file_name(filename)
                .mime_str("application/json")?,
        ))
}

#[cfg(test)]
#[tokio::test]
async fn upload_uses_distinct_file_indices_matching_the_payload() {
    use futures_util::StreamExt;
    let form = showcase_upload(
        "mint.json".into(),
        b"preview".to_vec(),
        b"{}".to_vec(),
        [None, None],
    )
    .unwrap();
    let mut stream = form.into_stream();
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        bytes.extend_from_slice(&chunk.unwrap());
    }
    let body = String::from_utf8(bytes).unwrap();
    for (index, name) in ["showcase.png", "mint.json"].iter().enumerate() {
        let field = format!(r#"name="files[{index}]"; filename="{name}""#);
        assert_eq!(body.matches(&field).count(), 1);
    }
    let payload: serde_json::Value =
        serde_json::from_str(body.lines().find(|line| line.starts_with('{')).unwrap()).unwrap();
    assert_eq!(
        payload["attachments"],
        serde_json::json!([{"id":0,"filename":"showcase.png"},{"id":1,"filename":"mint.json"}])
    );
}

// Components V2 keeps the copyable code blocks below the downloadable file.
fn showcase_message(filename: &str, codes: [Option<String>; 2]) -> serde_json::Value {
    use serde_json::json;
    let mut components = vec![
        json!({"type": 12, "items": [{"media": {"url": "attachment://showcase.png"}, "description": "Crosshair preset preview"}]}),
        json!({"type": 13, "file": {"url": format!("attachment://{filename}")}}),
    ];
    for (label, code) in ["CS2", "VALORANT"].into_iter().zip(codes) {
        if let Some(code) = code {
            components
                .push(json!({"type": 10, "content": format!("**{label}**\n```\n{code}\n```")}));
        }
    }
    components.push(json!({"type":1,"components":[{"type":2,"style":1,"custom_id":TRY,"label":"Try in Crosshair-RS"}]}));
    json!({"flags": 1 << 15, "allowed_mentions":{"parse":[]}, "components":components,
        "attachments":[{"id":0,"filename":"showcase.png"},{"id":1,"filename":filename}]})
}

#[cfg(test)]
#[test]
fn only_compatible_codes_follow_the_file() {
    let payload = showcase_message("mint.json", [None, Some("0;P;c;5".into())]);
    let parts = payload["components"].as_array().unwrap();
    assert_eq!(parts.len(), 4);
    assert_eq!(parts[3]["components"][0]["custom_id"], TRY);
    assert_eq!(parts[1]["file"]["url"], "attachment://mint.json");
    assert_eq!(parts[2]["content"], "**VALORANT**\n```\n0;P;c;5\n```");
}

#[cfg_attr(not(unix), allow(dead_code))]
enum WorkerReply {
    Preview(String, Vec<u8>, [Option<String>; 2], Option<Vec<u8>>),
    Rejected(String),
}

#[cfg(unix)]
async fn render(author: &str, username: &str, is_code: bool, data: &[u8]) -> Result<WorkerReply> {
    use std::time::Duration;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::UnixStream,
    };

    async fn read_field(socket: &mut UnixStream, limit: usize) -> Result<Vec<u8>> {
        let len = socket.read_u32().await? as usize;
        ensure!(len > 0 && len <= limit, "Invalid worker response length");
        let mut bytes = vec![0; len];
        socket.read_exact(&mut bytes).await?;
        Ok(bytes)
    }

    tokio::time::timeout(Duration::from_secs(35), async {
        let mut socket = UnixStream::connect("/run/crosshair/showcase.sock").await?;
        for data in [author.as_bytes(), username.as_bytes()] {
            socket.write_u32(data.len().try_into()?).await?;
            socket.write_all(data).await?;
        }
        socket.write_u8(u8::from(is_code)).await?;
        socket.write_u32(data.len().try_into()?).await?;
        socket.write_all(data).await?;
        match socket.read_u8().await? {
            0 => {
                let filename = String::from_utf8(read_field(&mut socket, 128).await?)?;
                ensure!(
                    filename.ends_with(".json")
                        && filename
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.')),
                    "Invalid filename"
                );
                Ok(WorkerReply::Preview(
                    filename,
                    read_field(&mut socket, 4 * 1024 * 1024).await?,
                    serde_json::from_slice(&read_field(&mut socket, 8192).await?)?,
                    if is_code {
                        Some(read_field(&mut socket, 1024 * 1024).await?)
                    } else {
                        None
                    },
                ))
            }
            1 => Ok(WorkerReply::Rejected(String::from_utf8(
                read_field(&mut socket, 256).await?,
            )?)),
            _ => bail!("Invalid worker response"),
        }
    })
    .await?
}

#[cfg(not(unix))]
async fn render(_: &str, _: &str, _: bool, _: &[u8]) -> Result<WorkerReply> {
    bail!("Showcase rendering requires Linux containers.")
}
