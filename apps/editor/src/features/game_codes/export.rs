use anyhow::{Context, Result, bail, ensure};
use crosshair_core::{Anchor, ArmShape, Color, Content, Crosshair, DotShape, Outline, Preset};
use crosshair_sharecodes::{cs2, valorant};

struct Arms {
    directions: [bool; 4],
    length: f32,
    thickness: f32,
    gap: f32,
    color: Color,
}

#[derive(Clone, Copy, PartialEq)]
struct Arc {
    radius: f32,
    sweep: f32,
    stroke: f32,
    color: Color,
}

#[derive(Default)]
struct Design {
    arms: Vec<Arms>,
    arcs: Vec<Arc>,
    dot: Option<(f32, Color)>,
    outline: Option<Outline>,
}

impl Design {
    fn from_preset(preset: &Preset) -> Result<Self> {
        let mut design = Self::default();
        let mut shared_outline = None;
        for layer in preset
            .layers
            .iter()
            .filter(|l| l.visible && l.opacity > 0.0)
        {
            let t = layer.transform;
            let arc = matches!(
                layer.content,
                Content::Crosshair(Crosshair {
                    shape: ArmShape::Arc { .. },
                    ..
                })
            );
            ensure!(
                (arc || (t.x == 0.0 && t.y == 0.0))
                    && t.rotation % 360.0 == 0.0
                    && t.anchor == Anchor::Center,
                "Game codes need centered, unrotated layers ({}).",
                layer.name
            );
            ensure!(
                layer.effects.blur == 0.0,
                "Game codes cannot include layer blur ({}).",
                layer.name
            );
            let tint = |mut color: Color| {
                color.a = (f32::from(color.a) * layer.opacity).round() as u8;
                color
            };
            let mut outline = layer.effects.outline.clone();
            outline.thickness *= t.scale;
            outline.color = tint(outline.color);
            let outline = (outline.enabled && outline.thickness > 0.0 && outline.color.a > 0)
                .then_some(outline);
            ensure!(
                outline.as_ref().is_none_or(|o| o.blur == 0.0),
                "Game codes cannot include blurred outlines."
            );
            let dot = match &layer.content {
                Content::Crosshair(c) => {
                    if let ArmShape::Arc { radius, sweep } = c.shape {
                        ensure!(
                            c.arms == 1 && c.enabled_arms.as_slice() == [true] && c.blur == 0.0,
                            "CS2 needs a circle or four matching arcs."
                        );
                        design.arcs.push(Arc {
                            radius: radius * t.scale,
                            sweep,
                            stroke: c.thickness * t.scale,
                            color: tint(c.color),
                        });
                    } else if c.length > 0.0 && c.thickness > 0.0 && c.enabled_arms.contains(&true)
                    {
                        ensure!(
                            c.shape == ArmShape::Rectangle
                                && c.blur == 0.0
                                && c.arms == 4
                                && c.rotation.rem_euclid(90.0) == 0.0,
                            "Game codes need straight, unblurred arms on horizontal and vertical axes ({}).",
                            layer.name
                        );
                        let mut directions: [bool; 4] = c
                            .enabled_arms
                            .as_slice()
                            .try_into()
                            .context("Expected four arm directions.")?;
                        directions.rotate_right((c.rotation.rem_euclid(360.0) / 90.0) as usize);
                        design.arms.push(Arms {
                            directions,
                            length: c.length * t.scale,
                            thickness: c.thickness * t.scale,
                            gap: c.gap * t.scale,
                            color: tint(c.color),
                        });
                    } else if !c.dot.enabled || c.dot.diameter == 0.0 {
                        continue;
                    }
                    if c.dot.enabled && c.dot.diameter > 0.0 {
                        ensure!(
                            c.dot.shape == DotShape::Square,
                            "Change the center dot in “{}” to square or turn the dot off.",
                            layer.name
                        );
                        ensure!(
                            c.dot.blur == 0.0,
                            "Remove the blur from the center dot in “{}” or turn the dot off.",
                            layer.name
                        );
                        Some((c.dot.diameter * t.scale, tint(c.dot.color)))
                    } else {
                        None
                    }
                }
                Content::Rectangle(r)
                    if r.width == r.height && r.radius == 0.0 && r.width > 0.0 =>
                {
                    Some((r.width * t.scale, tint(r.color)))
                }
                other => bail!(
                    "Game codes cannot include the {} layer “{}”.",
                    other.kind_name().to_lowercase(),
                    layer.name
                ),
            };
            if let Some(dot) = dot {
                ensure!(
                    design.dot.replace(dot).is_none(),
                    "Game codes support one center dot."
                );
            }
            if let Some(previous) = &shared_outline {
                ensure!(
                    previous == &outline,
                    "Game codes need the same outline on every layer."
                );
            } else {
                shared_outline = Some(outline);
            }
        }
        ensure!(
            design.dot.is_some() || !design.arms.is_empty() || !design.arcs.is_empty(),
            "This crosshair has no visible arms or center dot."
        );
        design.outline = shared_outline.flatten();
        Ok(design)
    }

    fn color(&self) -> Color {
        self.arms
            .first()
            .map(|a| a.color)
            .or_else(|| self.arcs.first().map(|a| a.color))
            .or_else(|| self.dot.map(|(_, c)| c))
            .expect("a design has arms or a dot")
    }
}

pub fn cs2_code(preset: &Preset, screen_height: u16) -> Result<String> {
    let d = Design::from_preset(preset)?;
    ensure!(
        d.arms.len() <= 1,
        "This design has {} crosshair line layers. CS2 can export one.",
        d.arms.len()
    );
    let color = d.color();
    let arm = d.arms.first();
    if let Some(a) = arm {
        ensure!(
            matches!(a.directions, [true, true, true, _]),
            "CS2 supports four arms or a T with the top arm hidden."
        );
    }
    let (style, thickness, gap) = if let Some(&Arc {
        radius,
        sweep,
        stroke,
        ..
    }) = d.arcs.first()
    {
        ensure!(
            arm.is_none() && d.arcs.iter().all(|a| *a == d.arcs[0]),
            "CS2 needs matching arcs and cannot mix arcs and straight arms."
        );
        match (d.arcs.len(), sweep) {
            (1, 360.0) => {
                // Circle style draws a stroke one pixel thinner than its thickness setting.
                let thickness = d
                    .dot
                    .map_or(if stroke == 1.0 { 1.0 } else { stroke + 1.0 }, |d| d.0);
                let gap = radius - thickness + stroke / 2.0;
                (if gap == 0.0 { 1 } else { 3 }, thickness, gap)
            }
            (4, _) if sweep > 0.0 && sweep <= 90.0 => (9, stroke, radius - stroke / 2.0),
            _ => bail!("CS2 needs a full circle or four matching arcs."),
        }
    } else if let Some(a) = arm {
        if a.directions == [true; 4] && a.thickness == 2.0 * (a.length + a.gap) {
            (8, a.length, a.gap)
        } else {
            (4, a.thickness, a.gap)
        }
    } else {
        (6, d.dot.context("CS2 needs arms or a center dot.")?.0, 0.0)
    };
    if let Some((size, dot_color)) = d.dot {
        ensure!(
            size == thickness && color == dot_color,
            "CS2 requires the dot to match the arms’ thickness and color."
        );
    }
    let c = cs2::Crosshair {
        screen_height: Some(screen_height),
        style,
        color: rgba(color),
        outline_color: rgba(d.outline.as_ref().map_or(Color::BLACK, |o| o.color)),
        outline: d.outline.map_or(cs2::Outline::None, |o| {
            if o.thickness == 0.5 {
                cs2::Outline::TopLeft
            } else {
                cs2::Outline::Full(o.thickness)
            }
        }),
        length: arm.map_or(0.0, |a| a.length),
        thickness,
        gap,
        dot: d.dot.is_some(),
        t_style: arm.is_some_and(|a| !a.directions[3]),
        split_ratio: if style == 9 {
            d.arcs[0].sweep / 90.0
        } else {
            0.0
        },
    };
    Ok(cs2::encode(&c)?)
}

fn rgba(c: Color) -> [u8; 4] {
    [c.r, c.g, c.b, c.a]
}

fn pixels(n: f32, max: u8, name: &str) -> Result<u8> {
    ensure!(
        n.fract() == 0.0 && (0.0..=f32::from(max)).contains(&n),
        "VALORANT {name} must be a whole number from 0 to {max}."
    );
    Ok(n as u8)
}

pub fn valorant_code(preset: &Preset) -> Result<String> {
    let d = Design::from_preset(preset)?;
    ensure!(d.arcs.is_empty(), "VALORANT codes cannot include arcs.");
    let base = d.color();
    let matches_base = |color: Color| [color.r, color.g, color.b] == [base.r, base.g, base.b];
    let mut c = valorant::Crosshair {
        color: [base.r, base.g, base.b, 255],
        outline: d.outline.is_some(),
        ..Default::default()
    };
    if let Some(o) = d.outline {
        ensure!(
            [o.color.r, o.color.g, o.color.b] == [0; 3],
            "VALORANT outlines must be black."
        );
        c.outline_width = pixels(o.thickness, 6, "outline width")?;
        c.outline_opacity = valorant_opacity(o.color.a);
    }
    if let Some((size, color)) = d.dot {
        c.dot = true;
        c.dot_size = pixels(size, 6, "dot size")?;
        ensure!(
            matches_base(color),
            "Use the same color for the center dot and lines to export to VALORANT."
        );
        c.dot_opacity = valorant_opacity(color.a);
    }
    let mut groups: Vec<valorant::Lines> = Vec::new();
    for arm in d.arms {
        let [right, down, left, up] = arm.directions;
        ensure!(
            right == left && up == down,
            "VALORANT needs opposite arms in pairs."
        );
        let length = pixels(arm.length, 20, "arm length")?;
        let thickness = pixels(arm.thickness, 10, "arm thickness")?;
        let offset = pixels(arm.gap, 40, "line offset")?;
        ensure!(
            matches_base(arm.color),
            "Use the same color for all crosshair lines to export to VALORANT."
        );
        let alpha = valorant_opacity(arm.color.a);
        // The importer splits an unlinked line group into adjacent horizontal and vertical layers.
        if let Some(previous) = groups.last_mut()
            && previous.thickness == thickness
            && previous.offset == offset
            && previous.opacity == alpha
            && (right == (previous.horizontal == 0))
            && (up == (previous.vertical == 0))
        {
            if right {
                previous.horizontal = length;
            }
            if up {
                previous.vertical = length;
            }
            previous.unlinked = previous.horizontal != previous.vertical;
        } else {
            groups.push(valorant::Lines {
                enabled: true,
                opacity: alpha,
                horizontal: if right { length } else { 0 },
                vertical: if up { length } else { 0 },
                unlinked: right != up,
                thickness,
                offset,
                firing_error: false,
            });
        }
    }
    c.inner.enabled = false;
    c.outer.enabled = false;
    let fits_outer = |line: &valorant::Lines| line.horizontal.max(line.vertical) <= 10;
    match groups.as_slice() {
        [] => {}
        [line] if line.offset <= 20 => c.inner = line.clone(),
        [line] if fits_outer(line) => c.outer = line.clone(),
        [outer, inner] if fits_outer(outer) && inner.offset <= 20 => {
            c.outer = outer.clone();
            c.inner = inner.clone();
        }
        _ => bail!(
            "VALORANT supports an outer group (length up to 10, offset up to 40) behind an inner group (length and offset up to 20)."
        ),
    }
    Ok(valorant::encode(&c)?)
}

fn valorant_opacity(alpha: u8) -> f32 {
    let value = f32::from(alpha) / 255.0;
    let hundredths = (value * 100.0).round() / 100.0;
    if (hundredths * 255.0).round() as u8 == alpha {
        hundredths
    } else {
        (value * 1000.0).round() / 1000.0
    }
}
