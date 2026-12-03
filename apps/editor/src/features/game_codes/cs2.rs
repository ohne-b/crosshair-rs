use super::{color, cross, dot};
use anyhow::{Result, bail};
use crosshair_core::{ArmShape, Color, Crosshair, Layer, Outline};

pub(super) fn layers(c: crosshair_sharecodes::cs2::Crosshair) -> Result<Vec<Layer>> {
    let color = color(c.color);
    let (length, thickness, gap) = if c.screen_height.is_none() {
        // Classic codes omit resolution. Use a 1080p reference for their 480-line units.
        let thickness = (c.thickness * 2.25).round_ties_even().max(1.0);
        (
            (c.length * 2.25).round_ties_even(),
            thickness,
            (4.0 + c.gap).trunc() + (thickness / 2.0).ceil(),
        )
    } else {
        (c.length, c.thickness, c.gap)
    };
    let mut layers = Vec::new();
    let pixel_style = c.screen_height.is_some();
    let at_rest = if c.dot { thickness } else { 0.0 };
    let width = match c.outline {
        crosshair_sharecodes::cs2::Outline::None => 0.0,
        crosshair_sharecodes::cs2::Outline::Full(width) => width,
        // Native layer outlines are symmetric. Approximate CS2's top-left outline.
        crosshair_sharecodes::cs2::Outline::TopLeft => 0.5,
    };
    let outlined = |mut layer: Layer| {
        layer.effects.outline = Outline {
            enabled: width > 0.0,
            color: super::color(c.outline_color),
            thickness: width,
            blur: 0.0,
        };
        layer
    };
    match (pixel_style, c.style) {
        (true, 1 | 3 | 9) if thickness > 0.0 => {
            let radius = if c.style == 1 { at_rest } else { gap.max(1.0) };
            if c.style == 9 {
                let sweep = 90.0 * c.split_ratio.clamp(0.0, 1.0);
                if sweep > 0.0 {
                    for angle in [45.0, 135.0, 225.0, 315.0] {
                        layers.push(outlined(arc(
                            color,
                            radius + thickness / 2.0,
                            thickness,
                            sweep,
                            angle,
                        )));
                    }
                }
            } else {
                let width = (thickness - 1.0).max(1.0);
                layers.push(outlined(arc(
                    color,
                    radius + thickness - width / 2.0,
                    width,
                    360.0,
                    0.0,
                )));
            }
        }
        (true, 8) if thickness > 0.0 => {
            let gap = gap.max(0.0);
            let side = 2.0 * (gap + thickness);
            // Native arms allow 512 design pixels, while an output can span 1024.
            let scale = if side > 512.0 { 2.0 } else { 1.0 };
            let square = |a| Crosshair {
                length: thickness / scale,
                thickness: side / scale,
                gap: gap / scale,
                color: Color { a, ..color },
                ..Default::default()
            };
            if color.a == 255 {
                layers.push(outlined(cross("Square", square(255))));
            } else {
                // Composite all four sides before applying alpha, including at the corners.
                if width > 0.0 {
                    layers.push(outlined(cross("Square outline", square(0))));
                }
                let mut fill = cross("Square", square(255));
                fill.opacity = f32::from(color.a) / 255.0;
                layers.push(fill);
            }
            for layer in &mut layers {
                layer.transform.scale = scale;
                layer.effects.outline.thickness /= scale;
            }
        }
        (true, 6) => {}
        (_, 0..=7) if length > 0.0 && thickness > 0.0 => {
            let gap = if pixel_style && c.style == 0 {
                at_rest
            } else {
                gap.max(0.0)
            };
            layers.push(outlined(cross(
                "Crosshair",
                Crosshair {
                    enabled_arms: vec![true, true, true, !c.t_style],
                    length,
                    thickness,
                    gap,
                    color,
                    ..Default::default()
                },
            )));
        }
        (_, 0..=9) => {}
        _ => bail!("Unsupported CS2 crosshair style."),
    }
    if thickness > 0.0 && (c.dot || (pixel_style && c.style == 6)) {
        layers.push(outlined(dot(thickness, color)));
    }
    Ok(layers)
}

fn arc(color: Color, radius: f32, thickness: f32, sweep: f32, angle: f32) -> Layer {
    let mut layer = cross(
        "Arc",
        Crosshair {
            arms: 1,
            enabled_arms: vec![true],
            length: 1.0,
            gap: 0.0,
            thickness,
            shape: ArmShape::Arc { radius, sweep },
            rotation: angle,
            color,
            ..Default::default()
        },
    );
    // The native arc starts at its arm origin, one radius from the circle center.
    let (sin, cos) = angle.to_radians().sin_cos();
    layer.transform.x = -radius * cos;
    layer.transform.y = -radius * sin;
    layer
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosshair_core::Preset;
    use crosshair_renderer::Renderer;

    #[test]
    fn square_can_span_more_than_one_native_arm_width() -> Result<()> {
        let p = super::super::preset("CSUuxjo4vQFcVs9dokRKqARbwqWfvKBG7kGRGFbOPJfvDR")?;
        let r = Renderer::new()?.render(&p, 1.0, &|_| bail!("unexpected asset"))?;
        let filled = r
            .pixels
            .chunks_exact(4)
            .filter(|pixel| pixel[3] != 0)
            .count();
        assert_eq!(filled, 604 * 604 - 600 * 600);
        Ok(())
    }

    #[test]
    fn translucent_square_edges_meet_without_painting_the_corners_twice() -> Result<()> {
        let mut code = crosshair_sharecodes::cs2::decode("CSGO-G8oAC-RyvWc-Hi3CZ-voSwn-QJbfE")?;
        code.color[3] = 128;
        code.outline = crosshair_sharecodes::cs2::Outline::None;
        code.dot = false;
        code.gap = 3.0;
        code.thickness = 2.0;
        let mut p = Preset::new("Square");
        p.layers = layers(code)?;
        let raster = Renderer::new()?.render(&p, 1.0, &|_| bail!("unexpected asset"))?;
        let alpha: Vec<_> = raster.pixels.chunks_exact(4).map(|p| p[3]).collect();
        assert_eq!(alpha.iter().filter(|&&a| a == 128).count(), 64);
        assert!(alpha.iter().all(|&a| a == 0 || a == 128));
        code.outline = crosshair_sharecodes::cs2::Outline::Full(1.0);
        p.layers = layers(code)?;
        let outlined = Renderer::new()?.render(&p, 1.0, &|_| bail!("unexpected asset"))?;
        assert_eq!(
            outlined
                .pixels
                .chunks_exact(4)
                .filter(|p| p[3] == 128)
                .count(),
            64
        );
        Ok(())
    }
}
