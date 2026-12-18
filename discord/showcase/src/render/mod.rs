mod drawing;
mod style;
mod text;

use crosshair_renderer::{CanvasView, LayerBounds, Raster};
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, PixmapRef, Transform};

use crate::{Error, Result, ValidatedPreset};

pub use style::{HEIGHT, WIDTH};

const TARGET_SIZE: f32 = 230.0;

/// Attribution is caller-supplied (e.g. authenticated Discord user), not
/// inferred from untrusted JSON. The card contains no download UI or badges.
pub struct ShowcaseCard<'a> {
    pub preset: &'a ValidatedPreset,
    pub author: Option<&'a str>,
}

/// Compact, single-panel image renderer. Branding and fonts are cached across cards.
pub struct ShowcaseRenderer<'font> {
    typography: text::Typography<'font>,
    background: Pixmap,
}

impl<'font> ShowcaseRenderer<'font> {
    pub fn new(manrope: &'font [u8]) -> Result<Self> {
        let typography = text::Typography::new(manrope)?;
        let mut background = drawing::background()?;
        let logo = Pixmap::decode_png(include_bytes!("../../assets/logo.png"))
            .map_err(|error| Error::Render(error.to_string()))?;
        let scale = style::LOGO_SIZE / logo.width().max(logo.height()) as f32;
        background.draw_pixmap(
            0,
            0,
            logo.as_ref(),
            &PixmapPaint {
                quality: FilterQuality::Bilinear,
                ..Default::default()
            },
            Transform::from_row(scale, 0.0, 0.0, scale, style::LOGO_X, style::LOGO_Y),
            None,
        );
        typography.body(
            &mut background,
            "crosshair-rs",
            style::BRAND_X,
            style::BRAND_BASELINE,
            style::BRAND_WIDTH,
            18.0,
            style::MUTED,
        )?;
        Ok(Self {
            typography,
            background,
        })
    }

    pub fn render_png(&self, card: ShowcaseCard<'_>) -> Result<Vec<u8>> {
        let mut canvas = self.background.clone();
        let metadata = card.preset.metadata();
        self.typography.title(&mut canvas, &metadata.name)?;
        let subtitle = match card.author {
            Some(author) => format!("by {}", text::normalize(author)?),
            None => "Community preset".to_owned(),
        };
        self.typography.body(
            &mut canvas,
            &subtitle,
            style::LEFT,
            style::SUBTITLE_BASELINE,
            style::TITLE_WIDTH,
            21.0,
            style::MUTED,
        )?;

        let zoom = card.preset.zoom;
        drawing::grid(&mut canvas, zoom);
        let (tiles, fit) = match &card.preset.preview {
            Some(frame) => (frame.tiles.as_slice(), zoom / frame.scale),
            None => (std::slice::from_ref(card.preset.raster.as_ref()), zoom),
        };
        for raster in tiles {
            let preview = PixmapRef::from_bytes(&raster.pixels, raster.width, raster.height)
                .ok_or_else(|| Error::Render("invalid preview raster buffer".into()))?;
            let origin_x =
                style::PREVIEW_X + style::PREVIEW_W / 2.0 + raster.origin[0] as f32 * fit;
            let origin_y =
                style::PREVIEW_Y + style::PREVIEW_H / 2.0 + raster.origin[1] as f32 * fit;
            canvas.draw_pixmap(
                0,
                0,
                preview,
                &PixmapPaint {
                    quality: if fit > 1.0 {
                        FilterQuality::Nearest
                    } else {
                        FilterQuality::Bilinear
                    },
                    ..Default::default()
                },
                Transform::from_row(fit, 0.0, 0.0, fit, origin_x, origin_y),
                None,
            );
        }
        canvas
            .encode_png()
            .map_err(|error| Error::Render(error.to_string()))
    }
}

/// Fit pixels relative to the crosshair's actual design origin. Preserve the
/// axes as the origin even for asymmetrical assets and odd-sized designs.
pub(crate) fn preview_view(raster: &Raster) -> CanvasView {
    let mut radius = 1.0_f32;
    for (index, pixel) in raster.pixels.chunks_exact(4).enumerate() {
        if pixel[3] == 0 {
            continue;
        }
        let x = (index as u32 % raster.width) as f32 + raster.origin[0] as f32;
        let y = (index as u32 / raster.width) as f32 + raster.origin[1] as f32;
        // Each pixel covers [x, x + 1) and [y, y + 1).
        radius = radius.max(-x).max(x + 1.0).max(-y).max(y + 1.0);
    }
    let zoom = TARGET_SIZE / (2.0 * radius);
    let scale = if zoom >= 8.0 { zoom.floor() } else { zoom };
    let half_w = style::PREVIEW_W / (2.0 * scale);
    let half_h = style::PREVIEW_H / (2.0 * scale);
    CanvasView {
        scale,
        visible: LayerBounds {
            left: -half_w,
            top: -half_h,
            right: half_w,
            bottom: half_h,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fit_ignores_transparent_padding() {
        let mut raster = Raster {
            width: 512,
            height: 512,
            origin: [-256, -256],
            pixels: vec![0; 512 * 512 * 4],
        };
        for y in 180..332usize {
            for x in 180..332usize {
                raster.pixels[(y * 512 + x) * 4 + 3] = 255;
            }
        }
        assert_eq!(preview_view(&raster).scale, TARGET_SIZE / 152.0);
    }
}
