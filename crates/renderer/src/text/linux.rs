use anyhow::{Context, Result, ensure};
use crosshair_core::Text;
use parley::{
    FontContext, FontFamily, FontStyle, FontWeight, Layout, LayoutContext, PositionedLayoutItem,
    StyleProperty,
};
use skrifa::{
    FontRef, GlyphId, MetadataProvider,
    instance::{LocationRef, NormalizedCoord, Size},
    outline::{DrawSettings, OutlinePen},
};
use tiny_skia::{Path, PathBuilder};

use super::{Glyph, MANROPE};

pub struct Fonts {
    fonts: FontContext,
    layout: LayoutContext<()>,
}

impl Fonts {
    pub fn new() -> Result<Self> {
        let mut fonts = FontContext::new();
        let families = fonts
            .collection
            .register_fonts(MANROPE.to_vec().into(), None);
        ensure!(!families.is_empty(), "Could not load Manrope");
        Ok(Self {
            fonts,
            layout: LayoutContext::new(),
        })
    }

    pub fn families(&mut self) -> Result<Vec<String>> {
        let mut names: Vec<_> = self
            .fonts
            .collection
            .family_names()
            .map(str::to_owned)
            .collect();
        names.sort_unstable();
        names.dedup();
        Ok(names)
    }

    pub fn layout(&mut self, value: &Text, content: &str) -> Result<Layout<()>> {
        ensure!(
            self.fonts
                .collection
                .family_id(&value.font_family)
                .is_some(),
            "Font '{}' is not installed; choose a replacement",
            value.font_family
        );
        let mut builder = self
            .layout
            .ranged_builder(&mut self.fonts, content, 1.0, false);
        builder.push_default(StyleProperty::FontFamily(FontFamily::named(
            &value.font_family,
        )));
        builder.push_default(StyleProperty::FontSize(value.size));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(f32::from(
            value.font_weight,
        ))));
        builder.push_default(StyleProperty::LetterSpacing(value.spacing));
        if value.italic {
            builder.push_default(StyleProperty::FontStyle(FontStyle::Italic));
        }
        let mut layout = builder.build(content);
        layout.break_all_lines(None);
        Ok(layout)
    }

    pub fn width(&self, layout: &Layout<()>) -> Result<f32> {
        Ok(layout.full_width())
    }

    pub fn paths(&self, value: &Text, layout: &Layout<()>) -> Result<Vec<Path>> {
        let mut glyphs = Vec::new();
        let mut remaining = 1_000_000;
        for line in layout.lines() {
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(span) = item else {
                    continue;
                };
                let run = span.run();
                let font = FontRef::from_index(run.font().data.as_ref(), run.font().index)?;
                let outlines = font.outline_glyphs();
                let coords: Vec<_> = run
                    .normalized_coords()
                    .iter()
                    .map(|coord| NormalizedCoord::from_bits(coord.to_bits()))
                    .collect();
                let skew = run
                    .synthesis()
                    .skew()
                    .unwrap_or_default()
                    .to_radians()
                    .tan();
                for glyph in span.positioned_glyphs() {
                    ensure!(glyphs.len() < 4096, "Text contains too many glyphs");
                    let outline = outlines
                        .get(GlyphId::new(glyph.id))
                        .context("Text has no outline. Choose a monochrome font.")?;
                    let mut pen = Pen {
                        path: PathBuilder::new(),
                        remaining: &mut remaining,
                        skew,
                    };
                    let settings = DrawSettings::unhinted(
                        Size::new(run.font_size()),
                        LocationRef::new(&coords),
                    );
                    outline.draw(settings, &mut pen)?;
                    ensure!(*pen.remaining > 0, "Text outline is too complex");
                    // Parley already emits glyphs in visual order, including RTL runs.
                    glyphs.push(Glyph {
                        x: glyph.x,
                        y: glyph.y,
                        advance: glyph.advance,
                        direction: 1.0,
                        path: pen.path.finish(),
                    });
                }
            }
        }
        super::place(value, &glyphs)
    }
}

// Font outlines use y-up coordinates. Convert to the renderer's y-down space
// while enforcing the same per-document point limit as DirectWrite.
struct Pen<'a> {
    path: PathBuilder,
    remaining: &'a mut usize,
    skew: f32,
}

impl Pen<'_> {
    fn reserve(&mut self, points: usize) -> bool {
        *self.remaining = self.remaining.saturating_sub(points);
        *self.remaining > 0
    }
}

impl OutlinePen for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        if self.reserve(1) {
            self.path.move_to(x + self.skew * y, -y);
        }
    }

    fn line_to(&mut self, x: f32, y: f32) {
        if self.reserve(1) {
            self.path.line_to(x + self.skew * y, -y);
        }
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        if self.reserve(2) {
            self.path
                .quad_to(cx + self.skew * cy, -cy, x + self.skew * y, -y);
        }
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        if self.reserve(3) {
            self.path.cubic_to(
                x1 + self.skew * y1,
                -y1,
                x2 + self.skew * y2,
                -y2,
                x + self.skew * y,
                -y,
            );
        }
    }

    fn close(&mut self) {
        self.path.close();
    }
}
