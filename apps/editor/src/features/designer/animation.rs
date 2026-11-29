use super::{Field, FieldKind, apply_field, fields};
use anyhow::{Context, Result, bail, ensure};
use crosshair_core::*;
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn animation_for_edit(layer: &Layer, trigger: AnimationTrigger) -> Animation {
    layer
        .animations
        .iter()
        .find(|a| a.trigger == trigger)
        .cloned()
        .unwrap_or(Animation {
            enabled: false,
            trigger,
            ..Animation::default()
        })
}

fn animation_property(key: &str) -> Option<&'static str> {
    Some(match key {
        "/transform/x" => "x",
        "/transform/y" => "y",
        "/transform/scale" => "scale",
        "/transform/rotation" => "rotation",
        "/opacity" => "opacity",
        "/content/properties/length" => "length",
        "/content/properties/thickness" => "thickness",
        "/content/properties/gap" => "gap",
        "/content/properties/dot/diameter" => "dot_diameter",
        "/content/properties/color" => "color",
        "/content/properties/dot/color" => "dot_color",
        _ => return None,
    })
}

pub fn animated_document(
    base: &Preset,
    selected: &BTreeSet<Id>,
    trigger: AnimationTrigger,
) -> Preset {
    let mut animated = base.clone();
    for layer in &mut animated.layers {
        if selected.contains(&layer.id)
            && let Some(animation) = layer
                .animations
                .iter()
                .find(|a| a.trigger == trigger && a.enabled)
                .cloned()
        {
            animation.target.apply(layer, 1.0);
        }
    }
    animated
}

pub fn animation_fields(layer: &Layer, fonts: &[String], trigger: AnimationTrigger) -> Vec<Field> {
    let a = animation_for_edit(layer, trigger);
    let mut rows = vec![
        Field::toggle("/animation/enabled", "Enabled", a.enabled),
        Field::choice(
            "/animation/activation",
            "Activation",
            if a.activation == Activation::Hold {
                "hold"
            } else {
                "press"
            },
            &[("hold", "Hold"), ("press", "Press")],
        ),
        Field::number(
            "/animation/duration_ms",
            "Duration (ms)",
            a.duration_ms as f32,
            0.0,
            10_000.0,
        ),
        Field::section("Animated"),
    ];
    let mut animated = layer.clone();
    a.target.apply(&mut animated, 1.0);
    rows.extend(
        fields(&animated, fonts, false)
            .into_iter()
            .filter_map(|mut field| {
                let property = animation_property(&field.key)?;
                if property == "color"
                    && !matches!(
                        layer.content,
                        Content::Crosshair(_)
                            | Content::Rectangle(_)
                            | Content::Ellipse(_)
                            | Content::Triangle(_)
                    )
                {
                    return None;
                }
                if property == "dot_diameter" {
                    field.label = "Dot diameter".into();
                }
                if property == "dot_color" {
                    field.label = "Dot color".into();
                }
                if property == "color" && matches!(layer.content, Content::Crosshair(_)) {
                    field.label = "Line color".into();
                }
                field.key = format!("@animated:{}", field.key);
                Some(field)
            }),
    );
    let enum_value = |value| {
        serde_json::to_value(value)
            .unwrap()
            .as_str()
            .unwrap()
            .to_owned()
    };
    rows.extend([
        Field::section("Timing"),
        Field::choice(
            "/animation/easing",
            "Easing",
            &enum_value(a.easing),
            &[("linear", "Linear"), ("smooth", "Smooth")],
        ),
    ]);
    if a.activation == Activation::Hold {
        let release = serde_json::to_value(a.release).unwrap();
        rows.push(Field::choice(
            "/animation/release",
            "On release",
            release.as_str().unwrap(),
            &[("return", "Return"), ("reset", "Reset"), ("pause", "Pause")],
        ));
    }
    rows.push(Field::toggle("/animation/repeat", "Repeat", a.repeat));
    let direction = serde_json::to_value(a.direction).unwrap();
    rows.extend([
        Field::choice(
            "/animation/direction",
            "Direction",
            direction.as_str().unwrap(),
            &[("one_way", "One way"), ("back_and_forth", "Back and forth")],
        ),
        Field::number(
            "/animation/delay_ms",
            "Delay (ms)",
            a.delay_ms as f32,
            0.0,
            10_000.0,
        ),
    ]);
    rows
}

pub fn animation_changed(layer: &Layer, key: &str, trigger: AnimationTrigger) -> bool {
    key.strip_prefix("@animated:")
        .and_then(animation_property)
        .is_some_and(|property| {
            layer
                .animations
                .iter()
                .find(|a| a.trigger == trigger)
                .is_some_and(|a| !serde_json::to_value(&a.target).unwrap()[property].is_null())
        })
}

pub fn apply_animation_field(
    layer: &mut Layer,
    key: &str,
    input: &str,
    fonts: &[String],
    trigger: AnimationTrigger,
) -> Result<()> {
    ensure!(!layer.locked, "Unlock this layer to edit it");
    if key == "@animation-remove" {
        layer.animations.retain(|a| a.trigger != trigger);
        return Ok(());
    }
    let mut changed = layer.clone();
    let mut animation = animation_for_edit(layer, trigger);
    if let Some(key) = key.strip_prefix("@inherit:") {
        let property = animation_property(key.trim_start_matches("@animated:"))
            .context("This property cannot be animated")?;
        let mut target = serde_json::to_value(&animation.target)?;
        target[property] = Value::Null;
        animation.target = serde_json::from_value(target)?;
    } else if let Some(key) = key.strip_prefix("@animated:") {
        let property = animation_property(key).context("This property cannot be animated")?;
        let mut animated = changed.clone();
        animation.target.apply(&mut animated, 1.0);
        apply_field(&mut animated, key, input, fonts)?;
        let value = serde_json::to_value(&animated)?
            .pointer(key)
            .context("This property is unavailable")?
            .clone();
        let mut target = serde_json::to_value(&animation.target)?;
        target[property] = value;
        animation.target = serde_json::from_value(target)?;
    } else {
        let field = animation_fields(layer, fonts, trigger)
            .into_iter()
            .find(|field| field.key == key)
            .context("This animation field is unavailable")?;
        let value = match field.kind {
            FieldKind::Number { min, max, .. } => {
                let number: f32 = input.parse().context("Enter a whole number")?;
                ensure!(
                    number.is_finite() && number.fract() == 0.0 && (min..=max).contains(&number),
                    "Enter a whole number from {min} to {max}"
                );
                json!(number as u32)
            }
            FieldKind::Toggle => json!(input.parse::<bool>()?),
            FieldKind::Choice(choices) => {
                ensure!(
                    choices.iter().any(|(value, _)| value == input),
                    "Choose a valid option"
                );
                json!(input)
            }
            _ => bail!("This animation field is not editable"),
        };
        let mut encoded = serde_json::to_value(&animation)?;
        *encoded
            .pointer_mut(key.trim_start_matches("/animation"))
            .context("The animation field is unavailable")? = value;
        animation = serde_json::from_value(encoded)?;
    }
    if let Some(existing) = changed.animations.iter_mut().find(|a| a.trigger == trigger) {
        *existing = animation;
    } else {
        changed.animations.push(animation);
    }
    validation::validate_layer_geometry(&changed)?;
    *layer = changed;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animated_canvas_shows_base_for_a_disabled_trigger() {
        let mut preset = Preset::new("Toggle preview");
        let selected = BTreeSet::from([preset.layers[0].id]);
        let trigger = AnimationTrigger::Fire;
        let base_x = preset.layers[0].transform.x;
        apply_animation_field(
            &mut preset.layers[0],
            "@animated:/transform/x",
            "10",
            &[],
            trigger,
        )
        .unwrap();

        for (enabled, expected_x) in [("true", 10.0), ("false", base_x), ("true", 10.0)] {
            apply_animation_field(
                &mut preset.layers[0],
                "/animation/enabled",
                enabled,
                &[],
                trigger,
            )
            .unwrap();
            let preview = animated_document(&preset, &selected, trigger);
            assert_eq!(preview.layers[0].transform.x, expected_x);
        }
    }

    #[test]
    fn animated_values_inherit_base_until_changed_and_validate_without_mutating_base() {
        let mut layer = Preset::new("Animated").layers.remove(0);
        let base = layer.clone();
        apply_animation_field(
            &mut layer,
            "@animated:/transform/x",
            "12",
            &[],
            AnimationTrigger::Fire,
        )
        .unwrap();
        apply_animation_field(
            &mut layer,
            "/animation/duration_ms",
            "250",
            &[],
            AnimationTrigger::Fire,
        )
        .unwrap();
        assert_eq!(layer.transform, base.transform);
        assert_eq!(layer.animations.first().unwrap().target.x, Some(12.0));
        assert!(animation_changed(
            &layer,
            "@animated:/transform/x",
            AnimationTrigger::Fire
        ));
        apply_animation_field(
            &mut layer,
            "/animation/duration_ms",
            "0",
            &[],
            AnimationTrigger::Fire,
        )
        .unwrap();
        assert_eq!(layer.animations.first().unwrap().duration_ms, 0);
        let before = layer.clone();
        for (key, value) in [
            ("/animation/duration_ms", "10001"),
            ("/animation/delay_ms", "10001"),
            ("@animated:/transform/x", "NaN"),
            ("@animated:/transform/x", "1.5"),
            ("@animated:/effects/blur", "10"),
        ] {
            assert!(
                apply_animation_field(&mut layer, key, value, &[], AnimationTrigger::Fire).is_err()
            );
            assert_eq!(layer, before);
        }
        apply_animation_field(
            &mut layer,
            "@inherit:@animated:/transform/x",
            "",
            &[],
            AnimationTrigger::Fire,
        )
        .unwrap();
        layer.transform.x = 7.0;
        assert!(!animation_changed(
            &layer,
            "@animated:/transform/x",
            AnimationTrigger::Fire
        ));
        assert_eq!(
            animation_fields(&layer, &[], AnimationTrigger::Fire)
                .iter()
                .find(|field| field.key == "@animated:/transform/x")
                .unwrap()
                .value,
            "7"
        );
        apply_animation_field(
            &mut layer,
            "@animation-remove",
            "",
            &[],
            AnimationTrigger::Fire,
        )
        .unwrap();
        assert!(layer.animations.is_empty());
    }
}
