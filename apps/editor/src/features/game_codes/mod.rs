mod cs2;
mod valorant;

use anyhow::{Result, bail, ensure};
use crosshair_core::{Color, Content, Crosshair, Dot, DotShape, Id, Layer, Preset};

pub fn preset(text: &str) -> Result<Preset> {
    let code = text.trim();
    let (name, layers) = if code.starts_with("CS") {
        (
            "CS2 crosshair",
            cs2::layers(crosshair_sharecodes::cs2::decode(code)?)?,
        )
    } else if code == "0" || code.contains(';') {
        (
            "VALORANT crosshair",
            valorant::layers(crosshair_sharecodes::valorant::decode(code)?),
        )
    } else {
        bail!("Copy a CS2 or VALORANT crosshair code first.");
    };
    ensure!(
        !layers.is_empty(),
        "This code has no visible crosshair at rest."
    );
    let preset = Preset {
        id: Id::new_v4(),
        name: name.into(),
        layers,
        revision: 0,
        modified_order: 0,
        favorite: false,
    };
    crosshair_core::validation::validate_preset_geometry(&preset)?;
    Ok(preset)
}

fn color([r, g, b, a]: [u8; 4]) -> Color {
    Color::rgba(r, g, b, a)
}

fn cross(name: &str, c: Crosshair) -> Layer {
    Layer::new(name, Content::Crosshair(c))
}

fn dot(size: f32, color: Color) -> Layer {
    cross(
        "Center dot",
        Crosshair {
            length: 0.0,
            dot: Dot {
                enabled: true,
                shape: DotShape::Square,
                diameter: size,
                color,
                blur: 0.0,
            },
            ..Default::default()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valorant_preserves_separate_arm_lengths_opacity_and_dot() {
        let preset = preset(" 0;P;c;5;h;0;d;1;z;3;0l;5;0g;1;0v;2;0a;0.5;1b;0 ").unwrap();
        let [horizontal, vertical, dot] = &preset.layers[..] else {
            panic!("expected three layers")
        };
        for (layer, length, mask) in [
            (horizontal, 5.0, [true, false, true, false]),
            (vertical, 2.0, [false, true, false, true]),
        ] {
            let Content::Crosshair(c) = &layer.content else {
                panic!("expected arms")
            };
            assert_eq!(c.length, length);
            assert_eq!(c.gap, 7.0);
            assert_eq!(c.enabled_arms, mask);
            assert_eq!(c.color, Color::rgba(0, 255, 255, 128));
            assert!(!layer.effects.outline.enabled);
        }
        let Content::Crosshair(c) = &dot.content else {
            panic!("expected dot")
        };
        assert_eq!((c.dot.shape, c.dot.diameter), (DotShape::Square, 3.0));
    }

    #[test]
    fn valorant_firing_offset_can_be_disabled_or_overridden() {
        for code in ["0;P;1b;0; 0f;0;", "0;P;1b;0;m;1"] {
            let p = preset(code).unwrap();
            let Content::Crosshair(c) = &p.layers[0].content else {
                panic!("expected arms")
            };
            assert_eq!(c.gap, 3.0);
        }
    }
}
