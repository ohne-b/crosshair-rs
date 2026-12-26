use anyhow::Result;
#[cfg(any(windows, target_os = "linux"))]
use anyhow::{Context, ensure};
use crosshair_core::Text;
#[cfg(any(windows, target_os = "linux"))]
use crosshair_core::TextLayout;
use tiny_skia::Path;
#[cfg(any(windows, target_os = "linux"))]
use tiny_skia::Transform;

pub(crate) struct TextRenderer {
    #[cfg(any(windows, target_os = "linux"))]
    native: Option<native::Fonts>,
}

impl TextRenderer {
    pub fn new() -> Result<Self> {
        Ok(Self {
            #[cfg(any(windows, target_os = "linux"))]
            native: None,
        })
    }

    #[cfg(any(windows, target_os = "linux"))]
    fn fonts(&mut self) -> Result<&mut native::Fonts> {
        if self.native.is_none() {
            self.native = Some(native::Fonts::new()?);
        }
        Ok(self.native.as_mut().expect("font service initialized"))
    }

    pub fn paths(&mut self, text: &Text) -> Result<Vec<Path>> {
        #[cfg(any(windows, target_os = "linux"))]
        {
            if text.content.is_empty() {
                return Ok(Vec::new());
            }
            let count = text.content.chars().count();
            ensure!(count <= 1024, "Text exceeds 1024 characters");
            if let TextLayout::Circle { radius, .. } = text.layout {
                ensure!(radius > 0.0, "Circular text radius must be positive");
                ensure!(
                    !text.content.contains(['\n', '\r']),
                    "Circular text must use one line"
                );
            }
            let fonts = self.fonts()?;
            let mut layout = fonts.layout(text, &text.content)?;
            if let TextLayout::Circle {
                radius,
                repeat: true,
                ..
            } = text.layout
            {
                let width = fonts.width(&layout)?;
                if width > 0.0 {
                    let copies = ((std::f32::consts::TAU * radius / width).floor() as usize)
                        .clamp(1, 1024 / count);
                    if copies > 1 {
                        layout = fonts.layout(text, &text.content.repeat(copies))?;
                    }
                }
            }
            fonts.paths(text, &layout)
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = text;
            anyhow::bail!("Text rendering is unavailable on this platform")
        }
    }

    pub fn font_families(&mut self) -> Result<Vec<String>> {
        #[cfg(any(windows, target_os = "linux"))]
        {
            self.fonts()?.families()
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            anyhow::bail!("System fonts are unavailable on this platform")
        }
    }
}

#[cfg(target_os = "linux")]
#[path = "text/linux.rs"]
mod native;

#[cfg(windows)]
#[path = "text/windows.rs"]
mod native;

#[cfg(any(windows, target_os = "linux"))]
const MANROPE: &[u8] = include_bytes!("../../../assets/fonts/Manrope.ttf");

#[cfg(any(windows, target_os = "linux"))]
struct Glyph {
    path: Option<Path>,
    x: f32,
    y: f32,
    advance: f32,
    direction: f32,
}

#[cfg(any(windows, target_os = "linux"))]
fn place(value: &Text, glyphs: &[Glyph]) -> Result<Vec<Path>> {
    let mut paths = Vec::new();
    for glyph in glyphs {
        let Some(path) = glyph.path.as_ref() else {
            continue;
        };
        let transform = match value.layout {
            TextLayout::Straight => Transform::from_translate(glyph.x, glyph.y),
            TextLayout::Circle {
                radius,
                start_angle,
                ..
            } => {
                ensure!(radius > 0.0, "Circular text radius must be positive");
                let center = glyph.x + glyph.direction * glyph.advance / 2.0;
                let angle = start_angle.to_radians() + center / radius;
                let rotation = angle + std::f32::consts::FRAC_PI_2;
                Transform::from_translate(-glyph.direction * glyph.advance / 2.0, 0.0).post_concat(
                    Transform::from_row(
                        rotation.cos(),
                        rotation.sin(),
                        -rotation.sin(),
                        rotation.cos(),
                        radius * angle.cos(),
                        radius * angle.sin(),
                    ),
                )
            }
        };
        paths.push(
            path.clone()
                .transform(transform)
                .context("Text geometry exceeds numeric limits")?,
        );
    }
    if matches!(value.layout, TextLayout::Straight) && !paths.is_empty() {
        let mut bounds = paths[0].bounds();
        for path in &paths[1..] {
            bounds = bounds
                .join(&path.bounds())
                .context("Text bounds are invalid")?;
        }
        let translation = Transform::from_translate(
            -(bounds.left() + bounds.right()) / 2.0,
            -(bounds.top() + bounds.bottom()) / 2.0,
        );
        paths = paths
            .into_iter()
            .map(|path| {
                path.transform(translation)
                    .context("Text bounds are invalid")
            })
            .collect::<Result<_>>()?;
    }
    Ok(paths)
}
