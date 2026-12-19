use std::sync::Arc;

use crosshair_core::{AnimationTrigger, Preset};
use crosshair_renderer::{AssetSource, CanvasFrame, CanvasView, LayerBounds, Raster, Renderer};

use super::style;
use crate::Warning;

const BASE_SIZE: f32 = 230.0;
const TRIGGER_SIZE: f32 = 240.0;

#[derive(Clone, Copy)]
pub(super) struct Area {
    pub cx: f32,
    pub cy: f32,
    pub width: f32,
    pub height: f32,
}

impl Area {
    pub const BASE: Self = Self {
        cx: style::PREVIEW_X + style::PREVIEW_W / 2.0,
        cy: style::PREVIEW_Y + style::PREVIEW_H / 2.0,
        width: style::PREVIEW_W,
        height: style::PREVIEW_H,
    };
}

pub(crate) struct Panel {
    pub(super) area: Area,
    pub(super) label: Option<&'static str>,
    pub(super) zoom: f32,
    pub(super) raster: Arc<Raster>,
    pub(super) frame: Option<CanvasFrame>,
}

pub(crate) fn panels(
    preset: &Preset,
    base: &Arc<Raster>,
    renderer: &mut Renderer,
    source: &impl AssetSource,
    warnings: &mut Vec<Warning>,
) -> Vec<Panel> {
    use AnimationTrigger::{Aim, Fire, Movement};
    let mut poses = Vec::new();
    for (trigger, label) in [(Aim, "ADS"), (Fire, "Fire"), (Movement, "Movement")] {
        // Each column starts from Base, independent of playback timing and other triggers.
        let mut pose = None;
        for (index, layer) in preset.layers.iter().enumerate().filter(|(_, l)| l.visible) {
            if let Some(animation) = layer
                .animations
                .iter()
                .find(|a| a.trigger == trigger && a.effective_for(layer))
            {
                let design = pose.get_or_insert_with(|| preset.clone());
                animation.target.apply(&mut design.layers[index], 1.0);
            }
        }
        let Some(pose) = pose else { continue };
        let Ok(raster) = renderer.render(&pose, 1.0, source) else {
            // Keep an otherwise valid preset shareable if an extreme target exceeds render limits.
            warnings.push(Warning::AnimationBaseStateOnly);
            poses.clear();
            break;
        };
        poses.push((label, pose, raster));
    }
    if poses.is_empty() {
        return vec![panel(
            renderer,
            source,
            preset,
            base.clone(),
            Area::BASE,
            None,
            zoom(base, BASE_SIZE),
        )];
    }
    let scale = poses
        .iter()
        .map(|(_, _, raster)| zoom(raster, TRIGGER_SIZE))
        .fold(f32::INFINITY, f32::min);
    let margin = 20.0;
    let spacing = (style::WIDTH as f32 - 2.0 * margin) / poses.len() as f32;
    poses
        .into_iter()
        .enumerate()
        .map(|(index, (label, pose, raster))| {
            let area = Area {
                cx: margin + (index as f32 + 0.5) * spacing,
                cy: 280.0,
                width: spacing - margin,
                height: 284.0,
            };
            panel(renderer, source, &pose, raster, area, Some(label), scale)
        })
        .collect()
}

fn panel(
    renderer: &mut Renderer,
    source: &impl AssetSource,
    design: &Preset,
    raster: Arc<Raster>,
    area: Area,
    label: Option<&'static str>,
    zoom: f32,
) -> Panel {
    let half_w = area.width / (2.0 * zoom);
    let half_h = area.height / (2.0 * zoom);
    let view = CanvasView {
        scale: zoom,
        visible: LayerBounds {
            left: -half_w,
            top: -half_h,
            right: half_w,
            bottom: half_h,
        },
    };
    // The editor snaps geometry at native size before magnifying it.
    let frame = if zoom > 1.0 {
        renderer
            .render_canvas(design, view, source, || false)
            .ok()
            .filter(|f| {
                f.tiles
                    .iter()
                    .any(|tile| tile.pixels.chunks_exact(4).any(|p| p[3] != 0))
            })
    } else {
        None
    };
    Panel {
        area,
        label,
        zoom,
        raster,
        frame,
    }
}

// Measure visible pixels around the design origin, including asymmetric offsets.
fn zoom(raster: &Raster, size: f32) -> f32 {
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
    let zoom = size / (2.0 * radius);
    if zoom >= 8.0 { zoom.floor() } else { zoom }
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
        assert_eq!(zoom(&raster, BASE_SIZE), BASE_SIZE / 152.0);
    }
}
