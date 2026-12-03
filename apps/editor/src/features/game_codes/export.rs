use anyhow::{Context, Result, bail, ensure};
use crosshair_core::{ArmShape, Color, Content, DotShape, Outline, Preset, Transform};
use crosshair_sharecodes::{cs2, valorant};

struct Arms {
    directions: [bool; 4],
    length: f32,
    thickness: f32,
    gap: f32,
    color: Color,
}

#[derive(Default)]
struct Design {
    arms: Vec<Arms>,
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
            ensure!(
                layer.transform == Transform::default(),
                "Game codes need centered layers at their original size and rotation ({}).",
                layer.name
            );
            ensure!(
                layer.effects.blur == 0.0 && layer.opacity == 1.0,
                "Game codes cannot include layer blur or partial layer opacity ({}).",
                layer.name
            );
            let outline = &layer.effects.outline;
            let outline = (outline.enabled && outline.thickness > 0.0 && outline.color.a > 0)
                .then_some(outline);
            ensure!(
                outline.is_none_or(|o| o.blur == 0.0),
                "Game codes cannot include blurred outlines."
            );
            let dot = match &layer.content {
                Content::Crosshair(c) => {
                    if c.length > 0.0 && c.thickness > 0.0 && c.enabled_arms.contains(&true) {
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
                            length: c.length,
                            thickness: c.thickness,
                            gap: c.gap,
                            color: c.color,
                        });
                    } else if !c.dot.enabled || c.dot.diameter == 0.0 {
                        continue;
                    }
                    if c.dot.enabled && c.dot.diameter > 0.0 {
                        ensure!(
                            c.dot.shape == DotShape::Square && c.dot.blur == 0.0,
                            "Game codes need a square center dot without blur."
                        );
                        Some((c.dot.diameter, c.dot.color))
                    } else {
                        None
                    }
                }
                Content::Rectangle(r)
                    if r.width == r.height && r.radius == 0.0 && r.width > 0.0 =>
                {
                    Some((r.width, r.color))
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
            if let Some(previous) = shared_outline {
                ensure!(
                    previous == outline,
                    "Game codes need the same outline on every layer."
                );
            }
            shared_outline = Some(outline);
        }
        ensure!(
            design.dot.is_some() || !design.arms.is_empty(),
            "This crosshair has no visible arms or center dot."
        );
        design.outline = shared_outline.flatten().cloned();
        Ok(design)
    }

    fn color(&self) -> Color {
        self.arms
            .first()
            .map(|a| a.color)
            .or_else(|| self.dot.map(|(_, c)| c))
            .expect("a design has arms or a dot")
    }
}

pub fn cs2_code(preset: &Preset, screen_height: u16) -> Result<String> {
    let d = Design::from_preset(preset)?;
    ensure!(d.arms.len() <= 1, "CS2 supports one set of arms.");
    let color = d.color();
    let arm = d.arms.first();
    let thickness = arm.map_or_else(|| d.dot.unwrap().0, |a| a.thickness);
    if let Some((size, dot_color)) = d.dot {
        ensure!(
            size == thickness && color == dot_color,
            "CS2 requires the dot to match the arms’ thickness and color."
        );
    }
    if let Some(a) = arm {
        ensure!(
            matches!(a.directions, [true, true, true, _]),
            "CS2 supports four arms or a T with the top arm hidden."
        );
    }
    let square = arm.is_some_and(|a| {
        a.directions == [true; 4]
            && a.thickness == 2.0 * (a.length + a.gap)
            && a.color.a == 255
            && d.dot.is_none()
    });
    let c = cs2::Crosshair {
        screen_height: Some(screen_height),
        style: if square {
            8
        } else if arm.is_some() {
            4
        } else {
            6
        },
        color: rgba(color),
        outline_color: rgba(d.outline.as_ref().map_or(Color::BLACK, |o| o.color)),
        outline: d
            .outline
            .map_or(cs2::Outline::None, |o| cs2::Outline::Full(o.thickness)),
        length: arm.map_or(0.0, |a| a.length),
        thickness: if square {
            arm.unwrap().length
        } else {
            thickness
        },
        gap: arm.map_or(0.0, |a| a.gap),
        dot: d.dot.is_some(),
        t_style: arm.is_some_and(|a| !a.directions[3]),
        split_ratio: 0.0,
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
    let base = d.color();
    let opacity = |color: Color| -> Result<f32> {
        ensure!(
            [color.r, color.g, color.b] == [base.r, base.g, base.b],
            "VALORANT uses one color for the arms and dot."
        );
        Ok(f32::from(color.a) / 255.0)
    };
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
        c.outline_opacity = f32::from(o.color.a) / 255.0;
    }
    if let Some((size, color)) = d.dot {
        c.dot = true;
        c.dot_size = pixels(size, 6, "dot size")?;
        c.dot_opacity = opacity(color)?;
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
        let alpha = opacity(arm.color)?;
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
