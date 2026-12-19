use anyhow::Result;
use serenity::all::*;

pub const TRY: &str = "showcase:try";

type Link = Result<String, &'static str>;

fn launch_link(url: &str, channel: ChannelId, id: AttachmentId, filename: &str, now: u64) -> Link {
    let stem = filename.strip_suffix(".json").ok_or("not JSON")?;
    // Match the two slugs emitted by the worker and accepted by the published page.
    if !stem
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        || !stem.as_bytes().windows(8).enumerate().any(|(i, sep)| {
            sep == b"-shared-" && (1..=48).contains(&i) && (1..=48).contains(&(stem.len() - i - 8))
        })
    {
        return Err("unsupported showcase filename");
    }
    let prefix = format!("https://cdn.discordapp.com/attachments/{channel}/{id}/{filename}?");
    let query = url
        .strip_prefix(&prefix)
        .ok_or("attachment path mismatch")?;
    let (mut ex, mut issued, mut hm) = (None, None, None);
    for field in query.trim_end_matches('&').split('&') {
        let (key, value) = field.split_once('=').ok_or("invalid CDN query")?;
        let (slot, len) = match key {
            "ex" => (&mut ex, 8),
            "is" => (&mut issued, 8),
            "hm" => (&mut hm, 64),
            _ => return Err("unexpected CDN parameter"),
        };
        if slot.replace(value).is_some()
            || value.len() != len
            || !value.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("invalid CDN signature fields");
        }
    }
    let (Some(ex), Some(issued), Some(hm)) = (ex, issued, hm) else {
        return Err("incomplete CDN signature");
    };
    if u64::from_str_radix(ex, 16).map_err(|_| "invalid expiry")? <= now {
        return Err("expired CDN link");
    }
    // RC1 and Pages require this field order and lowercase hex.
    let signature = format!("ex={ex}&is={issued}&hm={hm}").to_ascii_lowercase();
    let link = format!("https://ohne-b.github.io/crosshair-rs/try.html#{prefix}{signature}");
    if link.len() > 512 {
        return Err("link exceeds button limit");
    }
    Ok(link)
}

fn attachment_link(files: &[Attachment], channel: ChannelId, now: u64) -> Link {
    let file = files
        .iter()
        .find(|f| f.filename.ends_with(".json"))
        .ok_or("missing JSON attachment")?;
    launch_link(&file.url, channel, file.id, &file.filename, now)
}

// Serenity 0.12 models top-level components as action rows, losing V2 file data.
#[derive(serde::Deserialize)]
struct Post {
    id: MessageId,
    channel_id: ChannelId,
    author: Author,
    #[serde(default)]
    attachments: Vec<Attachment>,
    #[serde(default)]
    components: Vec<serde_json::Value>,
}

#[derive(serde::Deserialize)]
struct Author {
    id: UserId,
}

impl Post {
    fn link(&self, original: &Message, now: u64) -> Link {
        if self.id != original.id
            || self.channel_id != original.channel_id
            || self.author.id != original.author.id
        {
            return Err("post identity mismatch");
        }
        let result = attachment_link(&self.attachments, self.channel_id, now);
        if result.is_ok() {
            return result;
        }
        for item in &self.components {
            if item["type"] != 13 {
                continue;
            }
            let file = &item["file"];
            // attachment:// is a reference to the top-level file, never a download URL.
            if let (Some(name), Some(url), Ok(id)) = (
                item["name"].as_str(),
                file["url"].as_str(),
                serde_json::from_value::<AttachmentId>(file["attachment_id"].clone()),
            ) && !url.starts_with("attachment://")
            {
                return launch_link(url, self.channel_id, id, name, now);
            }
        }
        result
    }
}

async fn resolve(http: &Http, original: &Message) -> Link {
    use serenity::http::{LightMethod, Request, Route};
    let now = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
    };
    let reason = match attachment_link(&original.attachments, original.channel_id, now()) {
        Ok(link) => return Ok(link),
        Err(reason) => reason,
    };
    eprintln!("Refreshing showcase attachment: {reason}.");
    let route = Route::ChannelMessage {
        channel_id: original.channel_id,
        message_id: original.id,
    };
    let post: Post = http
        .fire(Request::new(route, LightMethod::Get))
        .await
        .map_err(|err| match err {
            serenity::Error::Http(e)
                if e.status_code() == Some(serenity::http::StatusCode::FORBIDDEN) =>
            {
                "Discord denied access; check Read Message History"
            }
            serenity::Error::Http(e)
                if e.status_code() == Some(serenity::http::StatusCode::NOT_FOUND) =>
            {
                "post unavailable"
            }
            _ => "post lookup failed",
        })?;
    post.link(original, now())
}

pub async fn open(http: &Http, click: &ComponentInteraction) -> Result<()> {
    click.defer_ephemeral(http).await?;
    let reply = EditInteractionResponse::new();
    let reply = match resolve(http, &click.message).await {
        Ok(url) => reply.components(vec![CreateActionRow::Buttons(vec![
            CreateButton::new_link(url).label("Open Crosshair-RS"),
        ])]),
        Err(reason) => {
            eprintln!("Could not open showcase: {reason}.");
            reply.content(
                "Could not open this preset. Download the JSON file from the post instead.",
            )
        }
    };
    click.edit_response(http, reply).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NAME: &str = "nova-shared-training-grid.json";
    const BASE: &str = "https://cdn.discordapp.com/attachments/1/2/nova-shared-training-grid.json";

    fn signed() -> String {
        format!("{BASE}?ex=ffffffff&is=65c68ede&hm={}", "a".repeat(64))
    }

    fn file(url: &str) -> Attachment {
        serde_json::from_value(
            json!({"id":"2","filename":NAME,"size":128,"url":url,"proxy_url":url}),
        )
        .unwrap()
    }

    #[test]
    fn only_signed_matching_attachments_reach_the_rc1_page() {
        let link = |url: &str| {
            launch_link(
                url,
                ChannelId::new(1),
                AttachmentId::new(2),
                NAME,
                1_800_000_000,
            )
        };
        let url = signed();
        let reordered = format!("{BASE}?hm={}&is=65c68ede&ex=ffffffff&", "A".repeat(64));
        let expected = format!("https://ohne-b.github.io/crosshair-rs/try.html#{url}");
        assert_eq!(link(&reordered).unwrap(), expected);
        assert_eq!(link(&format!("{url}&")).unwrap(), expected);
        assert!(expected.len() <= 512);
        for bad in [
            url.replace("/1/", "/3/"),
            url.replace("/2/", "/4/"),
            url.replace(".com/", ".com.evil/"),
            url.replace(NAME, "other.json"),
            url.replace("ffffffff", "00000001"),
            url.replace("hm=", "other="),
            format!("{url}&ex=ffffffff"),
            format!("{url}#extra"),
            url[..url.len() - 1].into(),
            format!("attachment://{NAME}"),
        ] {
            assert!(link(&bad).is_err());
        }
    }

    #[tokio::test]
    async fn interaction_uses_its_own_attachment_before_reading_history() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let http = HttpBuilder::new("test")
            .proxy(format!("http://{}", listener.local_addr().unwrap()))
            .ratelimiter_disabled(true)
            .build();
        let mut original = Message::default();
        original.id = MessageId::new(8);
        original.channel_id = ChannelId::new(1);
        original.author.id = UserId::new(3);
        original.attachments.push(file(&signed()));
        let mut post = json!({"id":"8","channel_id":"1","author":{"id":"3"},
            "attachments":[file(&signed())], "components":super::super::showcase_message(NAME, [None,None])["components"]});
        let expected =
            tokio::time::timeout(std::time::Duration::from_secs(2), resolve(&http, &original))
                .await
                .unwrap()
                .unwrap();
        assert!(expected.ends_with(&signed()));
        original.attachments[0].url = signed().replace("ffffffff", "00000001");
        let fetch = async |message: &Message, status: &str, body: String| {
            let serve = async {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    request.push(socket.read_u8().await.unwrap());
                }
                assert!(request.starts_with(b"GET /api/v10/channels/1/messages/8 "));
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(response.as_bytes()).await.unwrap();
            };
            tokio::time::timeout(std::time::Duration::from_secs(5), async {
                tokio::join!(resolve(&http, message), serve).0
            })
            .await
            .unwrap()
        };
        assert_eq!(
            fetch(&original, "200 OK", post.to_string()).await.unwrap(),
            expected
        );
        original.attachments.clear();
        let denied = fetch(
            &original,
            "403 Forbidden",
            r#"{"code":50013,"message":"Missing Permissions"}"#.into(),
        )
        .await
        .unwrap_err();
        assert_eq!(denied, "Discord denied access; check Read Message History");
        post["attachments"] = json!([]);
        let lookup = |v| {
            serde_json::from_value::<Post>(v)
                .unwrap()
                .link(&original, 1_800_000_000)
        };
        assert!(lookup(post.clone()).is_err());
        post["components"][1] =
            json!({"type":13,"name":NAME,"file":{"url":signed(),"attachment_id":"2"}});
        assert_eq!(lookup(post.clone()).unwrap(), expected);
        post["author"]["id"] = json!("99");
        assert!(lookup(post).is_err());
    }
}
