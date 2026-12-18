use crosshair_showcase::{HEIGHT, PresetValidator, ShowcaseCard, ShowcaseRenderer, WIDTH};

const FONT: &[u8] = include_bytes!("../../assets/Manrope.ttf");

#[test]
fn invalid_banner_font_is_rejected() {
    assert!(ShowcaseRenderer::new(b"not a font").is_err());
    assert!(ShowcaseRenderer::new(&[]).is_err());
}

#[test]
fn card_has_a_solid_background_to_all_four_edges() {
    let preset = PresetValidator::default()
        .validate(include_bytes!("fixtures/preset-v1.json"))
        .unwrap();
    let renderer = ShowcaseRenderer::new(FONT).unwrap();
    let png = renderer
        .render_png(ShowcaseCard {
            preset: &preset,
            author: Some("Player"),
        })
        .unwrap();
    let image = image::load_from_memory(&png).unwrap().to_rgba8();
    assert_eq!(image.dimensions(), (WIDTH, HEIGHT));
    let background = image::Rgba([0x10, 0x11, 0x12, 255]);
    for (x, y) in [
        (0, 0),
        (WIDTH - 1, 0),
        (0, HEIGHT - 1),
        (WIDTH - 1, HEIGHT - 1),
        (24, 138),
        (48, 150),
    ] {
        assert_eq!(*image.get_pixel(x, y), background);
    }
}

#[test]
fn repeated_cards_are_deterministic_and_do_not_change_the_download() {
    let original = include_bytes!("fixtures/preset-v1.json");
    let preset = PresetValidator::default().validate(original).unwrap();
    let renderer = ShowcaseRenderer::new(FONT).unwrap();
    let a = renderer
        .render_png(ShowcaseCard {
            preset: &preset,
            author: Some("Player"),
        })
        .unwrap();
    let b = renderer
        .render_png(ShowcaseCard {
            preset: &preset,
            author: Some("Player"),
        })
        .unwrap();
    assert_eq!(a, b);
    assert_eq!(preset.original_json(), original);
}

#[test]
fn long_names_and_optional_attribution_are_handled_without_overflow() {
    let mut source: serde_json::Value =
        serde_json::from_slice(include_bytes!("fixtures/preset-v1.json")).unwrap();
    source["state"]["presets"][0]["name"] = "W".repeat(80).into();
    let preset = PresetValidator::default()
        .validate(&serde_json::to_vec(&source).unwrap())
        .unwrap();
    let renderer = ShowcaseRenderer::new(FONT).unwrap();
    for author in [
        None,
        Some("Player with a very long display name"),
        Some("A 🦀 B"),
    ] {
        let png = renderer
            .render_png(ShowcaseCard {
                preset: &preset,
                author,
            })
            .unwrap();
        let image = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(image.dimensions(), (WIDTH, HEIGHT));
        assert_eq!(image.get_pixel(WIDTH - 1, 0)[3], 255);
    }
    assert!(
        renderer
            .render_png(ShowcaseCard {
                preset: &preset,
                author: Some("   ")
            })
            .is_err()
    );
}

fn small_green(thickness: f32) -> image::RgbaImage {
    use crosshair_core::{AppState, Content, Profile, browse};
    let mut design = browse::presets()
        .into_iter()
        .find(|p| p.name == "Small green")
        .unwrap();
    let Content::Crosshair(cross) = &mut design.layers[0].content else {
        unreachable!()
    };
    cross.thickness = thickness;
    let profile = Profile::new("Default", design.id);
    let state = AppState {
        presets: vec![design],
        active_profile: profile.id,
        profiles: vec![profile],
        ..Default::default()
    };
    let source = serde_json::json!({
        "format": "crosshair-rs", "kind": "preset", "version": state.schema_version,
        "state": state, "assets": []
    });
    let preset = PresetValidator::default()
        .validate(&serde_json::to_vec(&source).unwrap())
        .unwrap();
    let png = ShowcaseRenderer::new(FONT)
        .unwrap()
        .render_png(ShowcaseCard {
            preset: &preset,
            author: Some("OhneB"),
        })
        .unwrap();
    image::load_from_memory(&png).unwrap().to_rgba8()
}

#[test]
fn small_green_spans_six_grid_cells() {
    let image = small_green(2.0);
    let cell = 38;
    for x in 380u32..645 {
        let dx = x.abs_diff(512);
        assert_eq!(image.get_pixel(x, 160)[0] > 16, dx % cell == 0);
        let green = image::Rgba([4, 255, 25, 255]);
        assert_eq!(
            *image.get_pixel(x, 313) == green,
            (512 - 3 * cell..512 + 3 * cell).contains(&x)
        );
        assert_eq!(
            *image.get_pixel(x, 313 - cell - 1) == green,
            (512 - cell..512 + cell).contains(&x)
        );
    }
}

#[test]
fn one_pixel_arm_snaps_to_one_side_of_the_axis() {
    let image = small_green(1.0);
    for x in 474..589 {
        assert_eq!(image.get_pixel(x, 260)[1] == 255, (512..550).contains(&x));
    }
}
