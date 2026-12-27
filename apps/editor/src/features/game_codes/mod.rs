mod cs2;
mod export;
pub mod native;
mod valorant;

pub use export::{cs2_code, valorant_code};

use anyhow::{Result, bail, ensure};
use crosshair_core::{Color, Content, Crosshair, Dot, DotShape, Id, Layer, Preset};
use crosshair_renderer::{Raster, Renderer};

pub fn verify_export(renderer: &mut Renderer, draft: &Preset, code: &str) -> Result<()> {
    let imported = preset(code)?;
    let no_images = |_| bail!("Game codes cannot include images.");
    let original = renderer.render(draft, 1.0, &no_images)?;
    let exported = renderer.render(&imported, 1.0, &no_images)?;
    ensure!(
        same_pixels(&original, &exported),
        "This game draws these layers differently. Try separating overlapping arms, dots, or outlines."
    );
    Ok(())
}

fn same_pixels(a: &Raster, b: &Raster) -> bool {
    if a.origin == b.origin && a.width == b.width && a.height == b.height {
        return a.pixels == b.pixels;
    }
    // Effects can leave transparent padding even when the visible pixels match.
    fn contains_visible(a: &Raster, b: &Raster) -> bool {
        a.pixels.chunks_exact(4).enumerate().all(|(i, pixel)| {
            if pixel[3] == 0 {
                return true;
            }
            let x = a.origin[0] - b.origin[0] + (i % a.width as usize) as i32;
            let y = a.origin[1] - b.origin[1] + (i / a.width as usize) as i32;
            if !(0..b.width as i32).contains(&x) || !(0..b.height as i32).contains(&y) {
                return false;
            }
            let offset = (y as usize * b.width as usize + x as usize) * 4;
            pixel == &b.pixels[offset..offset + 4]
        })
    }
    contains_visible(a, b) && contains_visible(b, a)
}

pub fn preset(text: &str) -> Result<Preset> {
    let code = text.trim();
    if code.starts_with("CRS") {
        return native::decode(code);
    }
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
        bail!("Copy a Crosshair-RS, CS2 or VALORANT crosshair code first.");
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

    #[test]
    fn game_exports_reproduce_the_static_draft() -> Result<()> {
        let mut renderer = crosshair_renderer::Renderer::new()?;
        let mut custom = Preset::new("Custom");
        let Content::Crosshair(c) = &mut custom.layers[0].content else {
            unreachable!()
        };
        c.length = 7.0;
        c.color = Color::rgba(23, 45, 67, 173);
        for p in [
            custom,
            preset("CSvbPubOq37zTGqtsPTP5QTrp5CB4xFXiKRLfzJsm49ZRe")?,
            preset("0;P;c;5;o;1;d;1;z;3;f;0;0b;0;1b;0")?,
        ] {
            let render = |renderer: &mut crosshair_renderer::Renderer, p: &Preset| {
                renderer.render(p, 1.0, &|_| bail!("unexpected asset"))
            };
            let before = render(&mut renderer, &p)?;
            for code in [cs2_code(&p, 1440)?, valorant_code(&p)?] {
                let after = render(&mut renderer, &preset(&code)?)?;
                assert_eq!(
                    (after.origin, after.width, after.height),
                    (before.origin, before.width, before.height)
                );
                assert_eq!(after.pixels, before.pixels, "{code}");
            }
        }
        let p = preset("0;P;0l;12;0g;1;0v;5;0o;3;0f;0;1l;8;1o;24;1f;0")?;
        let c = crosshair_sharecodes::valorant::decode(&valorant_code(&p)?)?;
        assert_eq!(
            (c.inner.horizontal, c.inner.vertical, c.outer.offset),
            (12, 5, 24)
        );
        assert!(cs2_code(&p, 1080).is_err());
        Ok(())
    }

    #[test]
    fn full_turns_export_like_zero_rotation() -> Result<()> {
        let mut renderer = Renderer::new()?;
        let mut draft = Preset::new("Full turn");
        for rotation in [-360.0, 360.0] {
            draft.layers[0].transform.rotation = rotation;
            verify_export(&mut renderer, &draft, &cs2_code(&draft, 1440)?)?;
            verify_export(&mut renderer, &draft, &valorant_code(&draft)?)?;
        }
        draft.layers[0].transform.rotation = 1.0;
        assert!(cs2_code(&draft, 1440).is_err());
        Ok(())
    }

    #[test]
    fn unsupported_drafts_explain_what_to_change() {
        let mut p = Preset::new("Test");
        p.layers[0].content = Content::Triangle(Default::default());
        for result in [cs2_code(&p, 1080), valorant_code(&p)] {
            assert!(result.unwrap_err().to_string().contains("triangle layer"));
        }
        p.layers[0].content = Content::Crosshair(Crosshair {
            length: 10.5,
            ..Default::default()
        });
        for result in [cs2_code(&p, 1080), valorant_code(&p)] {
            assert!(result.is_err());
        }
    }

    #[test]
    fn export_messages_identify_the_incompatible_part_of_browse_presets() {
        let presets = crosshair_core::browse::presets();
        let find = |name| presets.iter().find(|p| p.name == name).unwrap();
        let outlined = find("Red outline");
        let cs2 = cs2_code(outlined, 1080).unwrap_err().to_string();
        assert!(cs2.contains("2 crosshair line layers"));
        let valorant = valorant_code(outlined).unwrap_err().to_string();
        assert!(valorant.contains("same color for all crosshair lines"));
        assert!(!valorant.contains("dot"));

        let shotgun = cs2_code(find("Shotgun"), 1080).unwrap_err().to_string();
        assert!(shotgun.contains("square or turn the dot off"));
        assert!(!shotgun.contains("blur"));
    }

    #[test]
    fn copy_checks_layer_compositing_and_cs2_pixel_styles() -> Result<()> {
        let mut renderer = crosshair_renderer::Renderer::new()?;
        let mut p = Preset::new("Joined outline");
        let layer = &mut p.layers[0];
        let Content::Crosshair(c) = &mut layer.content else {
            unreachable!()
        };
        c.gap = 0.0;
        c.dot.enabled = true;
        c.dot.shape = DotShape::Square;
        layer.effects.outline.enabled = true;
        for code in [cs2_code(&p, 1080)?, valorant_code(&p)?] {
            assert!(verify_export(&mut renderer, &p, &code).is_err());
        }
        for code in [
            "CSFNGanRTXeXUTjf8MLRK8PL44FyxH8cqG77uQZXFfQbqE",
            "CSy6t3a2JoDKBd59fDUV5VPKpTCzon9CFQ4tdy5qURxEhF",
            "CS6HsXie3HzMSBVkhPtbkVtiVPZKLtREtj4aXmWaaUW2BY",
            "CSUuxjo4vQFcVs9dokRKqARbwqWfvKBG7kGRGFbOPJfvDR",
        ] {
            let p = preset(code)?;
            verify_export(&mut renderer, &p, &cs2_code(&p, 1080)?)?;
        }
        for code in [
            "0;P;o;0;0t;1;0l;2;0o;0;0a;1;0f;0;1b;0",
            "0;s;1;P;c;5;h;0;0l;3;0o;0;0a;0.802;0f;0;1b;0",
        ] {
            let p = preset(code)?;
            verify_export(&mut renderer, &p, &valorant_code(&p)?)?;
        }
        Ok(())
    }
}
