use super::{color, cross, dot};
use crosshair_core::{Color, Crosshair, Layer, Outline};

pub(super) fn layers(c: crosshair_sharecodes::valorant::Crosshair) -> Vec<Layer> {
    let mut layers = Vec::new();
    let color_at = |opacity: f32| {
        let mut color = color(c.color);
        color.a = (f32::from(color.a) * opacity).round() as u8;
        color
    };
    for (name, line) in [("Outer lines", c.outer), ("Inner lines", c.inner)] {
        if !line.enabled || line.thickness == 0 {
            continue;
        }
        let vertical = if line.unlinked {
            line.vertical
        } else {
            line.horizontal
        };
        // The game's stationary preview adds four pixels when firing error controls the gap.
        let gap = if line.firing_error && !c.override_firing_offset {
            line.offset + 4
        } else {
            line.offset
        };
        let mut arms = |name: &str, length: u8, mask: [bool; 4]| {
            if length != 0 {
                layers.push(cross(
                    name,
                    Crosshair {
                        length: length.into(),
                        thickness: line.thickness.into(),
                        gap: gap.into(),
                        enabled_arms: mask.into(),
                        color: color_at(line.opacity),
                        ..Default::default()
                    },
                ));
            }
        };
        if vertical == line.horizontal {
            arms(name, vertical, [true; 4]);
        } else {
            arms(
                &format!("{name} (horizontal)"),
                line.horizontal,
                [true, false, true, false],
            );
            arms(
                &format!("{name} (vertical)"),
                vertical,
                [false, true, false, true],
            );
        }
    }
    if c.dot {
        layers.push(dot(c.dot_size.into(), color_at(c.dot_opacity)));
    }
    for layer in &mut layers {
        layer.effects.outline = Outline {
            enabled: c.outline,
            color: Color::rgba(0, 0, 0, (c.outline_opacity * 255.0).round() as u8),
            thickness: c.outline_width.into(),
            blur: 0.0,
        };
    }
    layers
}
