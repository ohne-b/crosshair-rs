pub use crosshair_core::browse::presets;

#[cfg(test)]
mod tests {
    use super::*;
    use crosshair_core::{Content, Id, Preset};
    use crosshair_renderer::Raster;

    fn pixel(raster: &Raster, x: i32, y: i32) -> [u8; 4] {
        let x = x - raster.origin[0];
        let y = y - raster.origin[1];
        if x < 0 || y < 0 || x >= raster.width as i32 || y >= raster.height as i32 {
            return [0; 4];
        }
        let offset = (y as usize * raster.width as usize + x as usize) * 4;
        raster.pixels[offset..offset + 4].try_into().unwrap()
    }

    #[test]
    fn updated_designs_match_the_supplied_svg_geometry() -> anyhow::Result<()> {
        use crosshair_core::{AssetKind, Image};
        use crosshair_renderer::{AssetData, Renderer};
        let designs = presets();
        let mut renderer = Renderer::new()?;
        for (index, bytes, size) in [
            (0, include_bytes!("fixtures/shotgun.svg").as_slice(), 288.0),
            (
                7,
                include_bytes!("fixtures/small-white.svg").as_slice(),
                28.0,
            ),
            (8, include_bytes!("fixtures/teloqr.svg").as_slice(), 28.0),
        ] {
            let asset = Id::new_v4();
            let data = AssetData {
                kind: AssetKind::Svg,
                bytes: bytes.into(),
            };
            let mut reference = Preset::new("SVG reference");
            reference.layers[0].content = Content::Image(Image::new(asset, size, size));
            let expected = renderer.render(&reference, 1.0, &|_| Ok(data.clone()))?;
            let actual = renderer.render(&designs[index], 1.0, &|_| {
                anyhow::bail!("Native layers need no assets")
            })?;
            for y in -144..144 {
                for x in -144..144 {
                    let expected = pixel(&expected, x, y);
                    let actual = pixel(&actual, x, y);
                    // SVG edges are antialiased; native rectangular arms deliberately stay sharp.
                    if expected[3] != 0 && expected[3] != 255 {
                        continue;
                    }
                    assert!(
                        expected.iter().zip(actual).all(|(a, b)| a.abs_diff(b) <= 2),
                        "{} differs at ({x}, {y}): {expected:?} != {actual:?}",
                        designs[index].name
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn nine_reg_matches_the_supplied_design() -> anyhow::Result<()> {
        use crosshair_core::{AssetKind, Color, Image, Layer, Shape};
        use crosshair_renderer::{AssetData, Renderer};
        let preset = presets().remove(9);
        assert_eq!(preset.name, "9reg (Pro Gamer)");
        let asset = Id::new_v4();
        let data = AssetData {
            kind: AssetKind::Svg,
            bytes: include_bytes!("fixtures/9reg.svg").as_slice().into(),
        };
        let mut reference = Preset::new("SVG reference");
        reference.layers = vec![
            Layer::new(
                "Original native center",
                Content::Ellipse(Shape {
                    width: 2.0,
                    height: 2.0,
                    color: Color::rgba(244, 244, 245, 255),
                }),
            ),
            Layer::new("SVG", Content::Image(Image::new(asset, 32.0, 32.0))),
        ];
        let mut renderer = Renderer::new()?;
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 4.0] {
            let expected = renderer.render(&reference, scale, &|_| Ok(data.clone()))?;
            let actual = renderer.render(&preset, scale, &|_| {
                anyhow::bail!("Native layers need no assets")
            })?;
            for y in -64..64 {
                for x in -64..64 {
                    let expected = pixel(&expected, x, y);
                    let actual = pixel(&actual, x, y);
                    let px = ((x as f32 + 0.5) / scale).abs();
                    let py = ((y as f32 + 0.5) / scale).abs();
                    let stroke_corner = ((6.0..=6.5).contains(&px) && (1.0..=1.6).contains(&py))
                        || ((6.0..=6.5).contains(&py) && (1.0..=1.6).contains(&px));
                    // Only the black outer corners need the round-versus-miter join allowance.
                    let tolerance =
                        if stroke_corner && expected[..3] == [0; 3] && actual[..3] == [0; 3] {
                            50
                        } else if px > 7.0 || py > 7.0 {
                            0
                        } else if expected == [255; 4] {
                            2
                        } else {
                            20
                        };
                    assert!(
                        expected
                            .iter()
                            .zip(actual)
                            .all(|(a, b)| a.abs_diff(b) <= tolerance),
                        "9reg differs at {scale}x ({x}, {y}): {expected:?} != {actual:?}"
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn designs_are_valid_editable_and_copies_are_independent() -> anyhow::Result<()> {
        let designs = presets();
        assert_eq!(designs.len(), 102);
        let ids = designs
            .iter()
            .map(|p| p.id)
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(ids.len(), designs.len());
        let mut renderer = crosshair_renderer::Renderer::new()?;
        assert!(crosshair_core::browse::preset(Id::nil()).is_none());
        for preset in &designs {
            let equipped = crosshair_core::browse::preset(preset.id).unwrap();
            assert_eq!(equipped.name, preset.name);
            assert_eq!(equipped.layers.len(), preset.layers.len());
            for (a, b) in equipped.layers.iter().zip(&preset.layers) {
                assert_eq!(a.content, b.content);
                assert_eq!(a.effects, b.effects);
            }
            crosshair_core::validation::validate_preset_geometry(preset)?;
            assert!(
                preset
                    .layers
                    .iter()
                    .all(|layer| layer.content.asset_id().is_none() && !layer.locked)
            );
            let copy = preset.duplicate(&preset.name);
            assert_ne!(copy.id, preset.id);
            for (copied, original) in copy.layers.iter().zip(&preset.layers) {
                assert_ne!(copied.id, original.id);
                assert_eq!(copied.content, original.content);
            }
            let raster = renderer.render(preset, 1.0, &|_| anyhow::bail!("No assets expected"))?;
            assert!(raster.pixels.chunks_exact(4).any(|pixel| pixel[3] > 0));
        }
        assert_eq!(
            designs.iter().map(|p| p.id).collect::<Vec<_>>(),
            presets().iter().map(|p| p.id).collect::<Vec<_>>()
        );
        Ok(())
    }

    #[test]
    fn layered_player_presets_match_primary_game_codes() -> anyhow::Result<()> {
        let mut renderer = crosshair_renderer::Renderer::new()?;
        let catalog = presets();
        let players = crosshair_core::browse::section(&catalog, 2);
        for (name, code) in [
            (
                "Jinggg",
                "0;s;1;P;c;5;o;1;f;0;m;1;0t;3;0l;0;0v;1;0g;1;0o;0;0a;1;0f;0;1t;1;1l;4;1g;1;1o;0;1a;1;1m;0;1f;0",
            ),
            ("ZmjjKK", "0;P;h;0;d;1;f;0;0l;2;0v;2;0g;1;0o;1;0f;0;1b;0"),
            (
                "Sacy",
                "0;P;c;5;o;1;0t;1;0l;4;0o;1;0a;1;0f;0;1t;3;1o;2;1a;1;1m;0;1f;0",
            ),
        ] {
            let preset = players.iter().find(|p| p.name == name).unwrap();
            crate::features::game_codes::verify_export(&mut renderer, preset, code)?;
        }
        Ok(())
    }
}
