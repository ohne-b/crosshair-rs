use anyhow::{Result, ensure};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

pub enum FileKind {
    Document,
    Background,
    Image,
    Png,
    Svg,
    #[cfg(windows)]
    Executable,
}

impl FileKind {
    fn filter(&self) -> (&'static str, &'static [&'static str]) {
        match self {
            Self::Document => ("crosshair-rs files", &["json", "crosshair"]),
            Self::Background => ("Preview backgrounds", &["png", "jpg", "jpeg"]),
            Self::Image => ("Images", &["png", "jpg", "jpeg", "gif", "svg"]),
            Self::Png => ("PNG image", &["png"]),
            Self::Svg => ("SVG image", &["svg"]),
            #[cfg(windows)]
            Self::Executable => ("Applications", &["exe"]),
        }
    }

    pub fn accepts(&self, path: &std::path::Path) -> bool {
        let (_, extensions) = self.filter();
        path.extension().is_some_and(|ext| {
            extensions
                .iter()
                .any(|suffix| ext.eq_ignore_ascii_case(suffix))
        })
    }
}

fn check_url(url: &str) -> Result<()> {
    ensure!(
        url.starts_with("https://github.com/ohne-b/crosshair-rs")
            || url == crosshair_core::DISCORD_INVITE_URL
            || url == "https://slint.dev"
            || url == "https://www.gnu.org/licenses/gpl-3.0.en.html",
        "This link is not an application link"
    );
    Ok(())
}
