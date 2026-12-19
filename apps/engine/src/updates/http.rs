use std::{io::Write, time::Duration};

#[cfg(test)]
pub use crosshair_platform::http::HttpStatus;
pub use crosshair_platform::http::{Cancellation, is_not_found};

pub fn download(
    initial: &str,
    writer: &mut impl Write,
    limit: u64,
    deadline: Duration,
    cancellation: &Cancellation,
    progress: impl FnMut(u64, Option<u64>),
) -> anyhow::Result<u64> {
    crosshair_platform::http::download(
        super::manifest::request_target,
        initial,
        writer,
        limit,
        deadline,
        cancellation,
        progress,
    )
}
