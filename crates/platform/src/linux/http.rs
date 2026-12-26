use std::{
    io::{Read, Write},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use ureq::Agent;

#[derive(Debug)]
pub struct HttpStatus(pub u32);

impl std::fmt::Display for HttpStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Server returned HTTP {}", self.0)
    }
}
impl std::error::Error for HttpStatus {}

pub fn is_not_found(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<HttpStatus>()
        .is_some_and(|status| status.0 == 404)
}

#[derive(Default)]
pub struct Cancellation(AtomicBool);

impl Cancellation {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
    pub fn check(&self) -> Result<()> {
        ensure!(!self.is_cancelled(), "Download cancelled");
        Ok(())
    }
}

type RequestTarget = fn(&str, &str, bool) -> Result<(&'static str, String)>;

pub fn download(
    request_target: RequestTarget,
    initial: &str,
    writer: &mut impl Write,
    limit: u64,
    deadline: Duration,
    cancellation: &Cancellation,
    mut progress: impl FnMut(u64, Option<u64>),
) -> Result<u64> {
    let started = Instant::now();
    let mut url = initial.to_owned();
    for redirects in 0..=3 {
        cancellation.check()?;
        let (host, path) = request_target(&url, initial, redirects > 0)?;
        let remaining = deadline
            .checked_sub(started.elapsed())
            .context("Download timed out")?;
        // Never send a caller's unvalidated URL or let the HTTP client follow redirects.
        let config = Agent::config_builder()
            .max_redirects(0)
            .http_status_as_error(false)
            .user_agent("crosshair-rs/1")
            .timeout_global(Some(remaining))
            .timeout_connect(Some(Duration::from_secs(5)))
            .timeout_per_read(Some(Duration::from_secs(5)))
            .build();
        let mut response = Agent::new_with_config(config)
            .get(format!("https://{host}{path}"))
            .header("Accept-Encoding", "identity")
            .call()
            .map_err(|_| anyhow::anyhow!("Could not connect to the download server"))?;
        match response.status().as_u16() {
            301 | 302 | 303 | 307 | 308 => {
                url = response
                    .headers()
                    .get("location")
                    .context("Missing redirect destination")?
                    .to_str()?
                    .to_owned();
                continue;
            }
            200 => (),
            code => return Err(HttpStatus(code.into()).into()),
        }
        ensure!(
            response
                .headers()
                .get_all("content-encoding")
                .iter()
                .all(|v| v.as_bytes().eq_ignore_ascii_case(b"identity")),
            "Unexpected content encoding"
        );
        let total = response
            .headers()
            .get("content-length")
            .map(|v| Ok::<u64, anyhow::Error>(v.to_str()?.parse()?))
            .transpose()?;
        ensure!(
            total.is_none_or(|n| n > 0 && n <= limit),
            "Invalid download size"
        );
        let mut reader = response.body_mut().as_reader();
        let mut buffer = [0; 64 * 1024];
        let mut received = 0_u64;
        progress(0, total);
        loop {
            cancellation.check()?;
            ensure!(started.elapsed() < deadline, "Download timed out");
            let count = reader.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            received += count as u64;
            ensure!(received <= limit, "Download exceeds its size limit");
            writer.write_all(&buffer[..count])?;
            progress(received, total);
        }
        cancellation.check()?;
        ensure!(
            received > 0 && total.is_none_or(|n| n == received),
            "Incomplete download"
        );
        return Ok(received);
    }
    anyhow::bail!("Too many download redirects")
}
