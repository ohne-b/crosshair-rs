mod drawing;
mod panels;
use panels::Area;
pub(crate) use panels::{Panel, panels};
mod style;
mod text;

use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, PixmapRef, Transform};

use crate::{Error, Result, ValidatedPreset};

pub use style::{HEIGHT, WIDTH};

/// Attribution is caller-supplied (e.g. authenticated Discord user), not
/// inferred from untrusted JSON. The card contains no download UI or badges.
pub struct ShowcaseCard<'a> {
    pub preset: &'a ValidatedPreset,
    pub author: Option<&'a str>,
}

/// Showcase image renderer. Branding and fonts are cached across cards.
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
        )?;

        for panel in &card.preset.panels {
            let area = panel.area;
            drawing::grid(&mut canvas, panel.zoom, area);
            if let Some(label) = panel.label {
                self.typography.trigger(&mut canvas, label, area.cx);
            }
            let (tiles, fit) = match &panel.frame {
                Some(frame) => (frame.tiles.as_slice(), panel.zoom / frame.scale),
                None => (std::slice::from_ref(panel.raster.as_ref()), panel.zoom),
            };
            for raster in tiles {
                let preview = PixmapRef::from_bytes(&raster.pixels, raster.width, raster.height)
                    .ok_or_else(|| Error::Render("invalid preview raster buffer".into()))?;
                let origin_x = area.cx + raster.origin[0] as f32 * fit;
                let origin_y = area.cy + raster.origin[1] as f32 * fit;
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
        }
        canvas
            .encode_png()
            .map_err(|error| Error::Render(error.to_string()))
    }
}
