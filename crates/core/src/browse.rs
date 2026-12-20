use crate::{
    Color, Content, Crosshair, Dot, Freehand, Id, Layer, Point, Preset, Rectangle, Shape, Stroke,
};

/// Built-in designs use native geometry, so saved copies need no image assets.
pub fn presets() -> Vec<Preset> {
    defaults()
        .chain(CS2.iter().chain(VALORANT).map(player_preset))
        .collect()
}

const BASE: u128 = 0x43524200000000000000000000000000;

/// Equipping one player should not construct the entire collection in the engine.
pub fn preset(id: Id) -> Option<Preset> {
    let suffix = id.as_u128().checked_sub(BASE)?;
    if suffix <= DEFAULT_COUNT as u128 {
        return defaults().find(|p| p.id == id);
    }
    CS2.iter()
        .chain(VALORANT)
        .find(|p| p.0 == suffix)
        .map(player_preset)
}

fn defaults() -> impl Iterator<Item = Preset> {
    let red = Color::rgba(255, 0, 0, 255);
    let white = Color::rgba(255, 255, 255, 255);
    let cross = |name: &str, color, length, gap| {
        Layer::new(
            name,
            Content::Crosshair(Crosshair {
                color,
                length,
                gap,
                thickness: 2.0,
                ..Default::default()
            }),
        )
    };
    let outlined = |color| {
        let outline = Layer::new(
            "Outline",
            Content::Crosshair(Crosshair {
                color,
                length: 6.0,
                gap: 0.0,
                thickness: 4.0,
                ..Default::default()
            }),
        );
        vec![outline, cross("Cross", white, 4.0, 1.0)]
    };
    let mut shotgun = vec![
        Layer::new(
            "Center dot",
            Content::Crosshair(Crosshair {
                length: 0.0,
                dot: Dot {
                    enabled: true,
                    diameter: 6.0,
                    color: Color::rgba(5, 255, 0, 255),
                    ..Default::default()
                },
                ..Default::default()
            }),
        ),
        Layer::new(
            "Diagonal marks",
            Content::Crosshair(Crosshair {
                color: red,
                length: 2.0,
                thickness: 10.0,
                gap: 26.0,
                rotation: 45.0,
                ..Default::default()
            }),
        ),
    ];
    for (name, x, y, width, height) in [
        ("Upper left outer", -22.0, -14.0, 2.0, 4.0),
        ("Upper left inner", -14.0, -22.0, 4.0, 2.0),
        ("Upper right outer", 22.0, -14.0, 2.0, 4.0),
        ("Upper right inner", 14.0, -22.0, 4.0, 2.0),
        ("Lower left outer", -22.0, 14.0, 2.0, 4.0),
        ("Lower right outer", 22.0, 14.0, 2.0, 4.0),
        ("Lower left inner", -14.0, 22.0, 4.0, 2.0),
        ("Lower right inner", 15.0, 22.0, 4.0, 2.0),
    ] {
        let mut layer = Layer::new(
            name,
            Content::Rectangle(Rectangle {
                width,
                height,
                radius: 0.0,
                color: red,
            }),
        );
        layer.transform.x = x;
        layer.transform.y = y;
        shotgun.push(layer);
    }
    let mut teloqr = Layer::new(
        "Cross",
        Content::Crosshair(Crosshair {
            color: white,
            length: 3.5,
            thickness: 1.0,
            gap: 0.0,
            ..Default::default()
        }),
    );
    teloqr.transform.x = -0.5;
    teloqr.transform.y = 0.5;
    let mut nine_reg = vec![Layer::new(
        "Center dot",
        Content::Crosshair(Crosshair {
            length: 0.0,
            dot: Dot {
                enabled: true,
                color: Color::WHITE,
                ..Default::default()
            },
            ..Default::default()
        }),
    )];
    let arms = [
        ("Top", 0.0, -3.0, 180.0),
        ("Bottom", 0.0, 3.0, 0.0),
        ("Left", -3.0, 0.0, 90.0),
        ("Right", 3.0, 0.0, 270.0),
    ];
    // shortcut: strokes round SVG miter corners; use miter joins if native strokes gain them.
    for (name, x, y, rotation) in arms {
        let mut layer = Layer::new(
            format!("{name} outline"),
            Content::Freehand(Freehand {
                strokes: vec![Stroke {
                    points: vec![
                        Point { x: 0.0, y: -3.0 },
                        Point { x: 1.0, y: 3.0 },
                        Point { x: -1.0, y: 3.0 },
                        Point { x: 0.0, y: -3.0 },
                    ],
                    width: 1.0,
                    color: Color::rgba(0, 0, 0, 61),
                    erase: false,
                }],
            }),
        );
        layer.transform.x = x;
        layer.transform.y = y;
        layer.transform.rotation = rotation;
        nine_reg.push(layer);
    }
    nine_reg.push(Layer::new(
        "Diamond outline",
        Content::Crosshair(Crosshair {
            length: (2.83 - 1.41) / std::f32::consts::SQRT_2,
            thickness: 2.83 * std::f32::consts::SQRT_2,
            gap: 1.41 / std::f32::consts::SQRT_2,
            rotation: 45.0,
            color: Color::rgba(0, 0, 0, 61),
            ..Default::default()
        }),
    ));
    let mut diamond = Layer::new(
        "Center diamond",
        Content::Rectangle(Rectangle {
            width: 1.41 * std::f32::consts::SQRT_2,
            height: 1.41 * std::f32::consts::SQRT_2,
            radius: 0.0,
            color: Color::rgba(255, 255, 255, 184),
        }),
    );
    diamond.transform.rotation = 45.0;
    nine_reg.push(diamond);
    for (name, x, y, rotation) in arms {
        let mut layer = Layer::new(
            name,
            Content::Triangle(Shape {
                width: 2.0,
                height: 6.0,
                color: white,
            }),
        );
        layer.transform.x = x;
        layer.transform.y = y;
        layer.transform.rotation = rotation;
        nine_reg.push(layer);
    }
    let designs: [(&str, Vec<Layer>); DEFAULT_COUNT] = [
        ("Shotgun", shotgun),
        ("Blue outline", outlined(Color::rgba(0, 0, 255, 204))),
        (
            "Small green",
            vec![cross("Cross", Color::rgba(4, 255, 25, 255), 3.0, 0.0)],
        ),
        ("Small red", vec![cross("Cross", red, 4.0, 0.0)]),
        ("Red outline", outlined(Color::rgba(255, 0, 0, 204))),
        ("White cross", vec![cross("Cross", white, 4.0, 2.0)]),
        (
            "Red chevron",
            vec![Layer::new(
                "Chevron",
                Content::Crosshair(Crosshair {
                    color: red,
                    length: 9.0,
                    thickness: 3.0,
                    gap: 0.0,
                    rotation: 45.0,
                    enabled_arms: vec![true, true, false, false],
                    dot: Dot {
                        enabled: true,
                        diameter: 3.0,
                        color: red,
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            )],
        ),
        ("Small white", vec![cross("Cross", white, 4.0, 0.0)]),
        ("TeloqR (CS Pro)", vec![teloqr]),
        ("9reg (Pro Gamer)", nine_reg),
    ];
    designs
        .into_iter()
        .enumerate()
        .map(|(index, (name, layers))| Preset {
            id: Id::from_u128(BASE + index as u128 + 1),
            name: name.into(),
            layers,
            revision: 0,
            modified_order: 0,
            favorite: false,
        })
}

const DEFAULT_COUNT: usize = 10;
pub const COUNTS: [i32; 3] = [
    DEFAULT_COUNT as i32,
    CS2.len() as i32,
    VALORANT.len() as i32,
];

pub fn section(catalog: &[Preset], index: i32) -> &[Preset] {
    let end = DEFAULT_COUNT + CS2.len();
    let range = match index {
        0 => 0..DEFAULT_COUNT,
        1 => DEFAULT_COUNT..end,
        2 => end..end + VALORANT.len(),
        _ => return &[],
    };
    catalog.get(range).unwrap_or_default()
}

// Keep the ID suffix stable when reordering. Each layer stores horizontal and
// vertical length, thickness, gap and opacity. Zero lengths denote a square dot.
type Arms = [u8; 5];
type Player = (u128, &'static str, [u8; 3], &'static [Arms], (f32, u8));

fn player_preset(&(id, name, [r, g, b], parts, (outline, opacity)): &Player) -> Preset {
    let mut layers = Vec::new();
    for &[horizontal, vertical, thickness, gap, alpha] in parts {
        let color = Color::rgba(r, g, b, alpha);
        let mut add = |name, length: u8, enabled_arms| {
            let mut layer = Layer::new(
                name,
                Content::Crosshair(Crosshair {
                    color,
                    length: length.into(),
                    thickness: thickness.into(),
                    gap: gap.into(),
                    enabled_arms,
                    dot: Dot {
                        enabled: length == 0,
                        shape: crate::DotShape::Square,
                        diameter: thickness.into(),
                        color,
                        blur: 0.0,
                    },
                    ..Default::default()
                }),
            );
            if outline > 0.0 {
                layer.effects.outline.enabled = true;
                layer.effects.outline.thickness = outline;
                layer.effects.outline.color.a = opacity;
            }
            layers.push(layer);
        };
        if horizontal == vertical {
            add(
                if horizontal == 0 {
                    "Center dot"
                } else {
                    "Crosshair"
                },
                horizontal,
                vec![true; 4],
            );
        } else {
            if horizontal > 0 {
                add("Horizontal", horizontal, vec![true, false, true, false]);
            }
            if vertical > 0 {
                add("Vertical", vertical, vec![false, true, false, true]);
            }
        }
    }
    Preset {
        id: Id::from_u128(BASE + id),
        name: name.into(),
        layers,
        revision: 0,
        modified_order: 0,
        favorite: false,
    }
}

#[rustfmt::skip]
const CS2: &[Player] = &[
    (1006, "910", [255, 255, 255], &[[2, 2, 2, 1, 200]], (0.0, 255)),
    (1023, "apEX", [255, 255, 0], &[[3, 3, 2, 2, 200]], (0.0, 255)),
    (1018, "Ax1Le", [0, 255, 255], &[[2, 2, 2, 1, 255]], (1.0, 255)),
    (1014, "b1t", [0, 255, 0], &[[2, 2, 2, 1, 255]], (0.0, 255)),
    (1036, "Boombl4", [0, 255, 255], &[[2, 2, 2, 1, 200]], (0.0, 255)),
    (1011, "broky", [255, 255, 0], &[[4, 4, 2, 2, 200]], (0.0, 255)),
    (1035, "degster", [0, 255, 255], &[[2, 2, 2, 2, 255]], (0.0, 255)),
    (1009, "device", [0, 255, 155], &[[2, 2, 2, 1, 255]], (0.0, 255)),
    (1001, "donk", [255, 255, 0], &[[2, 2, 2, 1, 255]], (0.0, 255)),
    (1044, "electronic", [0, 255, 0], &[[4, 4, 1, 2, 255]], (0.0, 255)),
    (1013, "EliGE", [0, 255, 0], &[[6, 6, 2, 0, 255]], (1.0, 255)),
    (1020, "FalleN", [255, 255, 0], &[[4, 4, 2, 0, 255]], (0.0, 255)),
    (1040, "flameZ", [0, 255, 255], &[[3, 3, 1, 3, 255], [0, 0, 1, 0, 255]], (0.0, 255)),
    (1010, "frozen", [0, 255, 0], &[[2, 2, 2, 1, 255]], (0.5, 150)),
    (1021, "gla1ve", [0, 255, 0], &[[4, 4, 2, 2, 255]], (0.0, 255)),
    (1033, "hades", [0, 255, 0], &[[2, 2, 2, 2, 255]], (0.0, 255)),
    (1026, "iM", [0, 255, 255], &[[4, 4, 1, 3, 250]], (0.0, 255)),
    (1031, "jabbi", [255, 255, 255], &[[2, 2, 2, 1, 255]], (0.0, 255)),
    (1024, "Jame", [250, 250, 250], &[[0, 0, 1, 0, 255]], (1.0, 255)),
    (1027, "Jimpphat", [0, 255, 145], &[[2, 2, 3, 1, 255]], (0.0, 255)),
    (1015, "jL", [0, 255, 135], &[[3, 3, 1, 2, 255]], (0.0, 255)),
    (1017, "karrigan", [0, 255, 0], &[[4, 4, 2, 1, 255]], (0.0, 255)),
    (1041, "kennyS", [0, 255, 0], &[[2, 2, 1, 1, 200]], (0.0, 255)),
    (1039, "kyousuke", [255, 255, 0], &[[2, 2, 3, 1, 255]], (0.0, 255)),
    (1004, "m0NESY", [0, 255, 255], &[[2, 2, 1, 1, 255]], (0.0, 255)),
    (1025, "Magisk", [0, 255, 135], &[[2, 2, 2, 1, 255]], (0.0, 255)),
    (1037, "malbsMd", [0, 255, 0], &[[2, 2, 1, 3, 255]], (0.5, 255)),
    (1029, "matys", [0, 255, 255], &[[10, 10, 1, 7, 255]], (0.0, 255)),
    (1038, "molodoy", [255, 255, 255], &[[3, 3, 1, 2, 255]], (0.0, 255)),
    (1016, "NAF", [0, 255, 145], &[[2, 2, 2, 1, 255]], (0.0, 255)),
    (1003, "NiKo", [0, 255, 145], &[[2, 2, 3, 2, 255]], (0.0, 255)),
    (1008, "ropz", [0, 255, 0], &[[4, 4, 1, 2, 255]], (0.0, 255)),
    (1005, "s1mple", [0, 255, 255], &[[2, 2, 2, 1, 255]], (0.0, 255)),
    (1043, "ScreaM", [0, 255, 0], &[[0, 0, 2, 0, 255]], (1.0, 255)),
    (1007, "sh1ro", [0, 255, 0], &[[3, 3, 1, 2, 200]], (0.0, 255)),
    (1030, "siuhy", [0, 255, 255], &[[4, 4, 1, 2, 200]], (0.0, 255)),
    (1032, "tabseN", [255, 255, 0], &[[4, 4, 1, 2, 255]], (0.0, 255)),
    (1012, "Twistzz", [0, 255, 255], &[[2, 2, 2, 1, 255]], (0.0, 255)),
    (1042, "w0nderful", [0, 255, 57], &[[2, 2, 2, 1, 255]], (0.0, 255)),
    (1034, "Wicadia", [0, 255, 53], &[[4, 4, 1, 2, 255]], (0.0, 255)),
    (1022, "XANTARES", [50, 250, 50], &[[5, 5, 1, 5, 255]], (0.0, 255)),
    (1028, "xertioN", [0, 0, 255], &[[4, 4, 2, 3, 255]], (1.0, 255)),
    (1019, "yuurih", [0, 255, 0], &[[2, 2, 3, 2, 255]], (0.0, 255)),
    (1002, "ZywOo", [218, 234, 123], &[[2, 2, 2, 2, 220]], (0.0, 255)),
];

#[rustfmt::skip]
const VALORANT: &[Player] = &[
    (2014, "Alfajer", [255, 255, 255], &[[2, 2, 2, 2, 255]], (0.0, 255)),
    (2002, "aspas", [255, 255, 255], &[[4, 4, 2, 0, 255]], (0.0, 255)),
    (2020, "Asuna", [255, 255, 255], &[[2, 2, 1, 3, 255]], (1.0, 255)),
    (2031, "AvovA", [0, 255, 255], &[[4, 4, 2, 2, 255]], (0.0, 255)),
    (2048, "benjyfishy", [255, 0, 0], &[[2, 2, 2, 1, 255]], (0.0, 255)),
    (2012, "Boaster", [0, 255, 255], &[[0, 0, 4, 0, 255]], (1.0, 255)),
    (2034, "BONECOLD", [255, 255, 255], &[[3, 3, 2, 3, 255]], (1.0, 255)),
    (2025, "Boostio", [255, 255, 255], &[[1, 1, 6, 3, 255]], (0.0, 255)),
    (2036, "BuZz", [0, 255, 255], &[[2, 2, 1, 2, 255]], (1.0, 255)),
    (2032, "ceNder", [255, 255, 0], &[[2, 2, 1, 3, 255]], (1.0, 255)),
    (2026, "Chronicle", [255, 0, 0], &[[2, 2, 1, 2, 255]], (1.0, 255)),
    (2007, "cNed", [255, 255, 255], &[[5, 5, 2, 0, 255]], (0.0, 255)),
    (2018, "crashies", [0, 255, 0], &[[4, 4, 2, 2, 255]], (0.0, 255)),
    (2039, "crow", [255, 255, 255], &[[1, 1, 1, 1, 255]], (1.0, 255)),
    (2003, "Demon1", [255, 255, 255], &[[3, 3, 1, 2, 255]], (1.0, 255)),
    (2040, "dephh", [255, 255, 255], &[[5, 5, 2, 2, 255]], (0.0, 255)),
    (2013, "Derke", [255, 255, 255], &[[4, 4, 1, 2, 255]], (1.0, 255)),
    (2028, "Enzo", [0, 255, 255], &[[6, 6, 1, 1, 255]], (0.0, 255)),
    (2024, "Ethan", [255, 255, 255], &[[6, 6, 1, 1, 255]], (1.0, 255)),
    (2005, "f0rsakeN", [255, 255, 255], &[[3, 3, 2, 0, 255]], (0.0, 255)),
    (2017, "FNS", [0, 255, 0], &[[3, 3, 2, 5, 255]], (1.0, 255)),
    (2037, "foxz", [0, 255, 0], &[[5, 5, 2, 2, 255]], (0.0, 255)),
    (2023, "jawgemo", [255, 255, 255], &[[1, 1, 4, 2, 255]], (0.0, 255)),
    (2043, "Jinggg", [0, 255, 255], &[[4, 2, 1, 0, 255], [0, 1, 3, 0, 255]], (1.0, 255)),
    (2046, "johnqt", [0, 255, 255], &[[4, 4, 2, 1, 255]], (0.0, 255)),
    (2029, "keloqz", [255, 255, 255], &[[6, 6, 2, 0, 255]], (0.0, 255)),
    (2010, "kiNgg", [255, 0, 0], &[[3, 3, 2, 2, 255]], (0.0, 255)),
    (2021, "Less", [255, 255, 255], &[[2, 2, 2, 0, 255], [0, 0, 2, 0, 255]], (1.0, 255)),
    (2006, "MaKo", [0, 255, 0], &[[4, 4, 2, 3, 255]], (1.0, 255)),
    (2027, "Mistic", [255, 255, 255], &[[2, 2, 1, 2, 255]], (1.0, 255)),
    (2016, "pANcada", [255, 255, 255], &[[3, 3, 2, 2, 255]], (0.0, 255)),
    (2009, "s0m", [255, 255, 255], &[[4, 4, 2, 3, 255]], (0.0, 255)),
    (2022, "Saadhak", [0, 255, 0], &[[4, 4, 2, 2, 255]], (1.0, 255)),
    (2047, "Sacy", [0, 255, 255], &[[2, 2, 3, 2, 255], [4, 4, 1, 1, 255]], (1.0, 255)),
    (2015, "ScreaM", [0, 255, 255], &[[0, 0, 3, 0, 255]], (1.0, 255)),
    (2019, "ShahZaM", [0, 255, 0], &[[5, 5, 2, 3, 128]], (1.0, 255)),
    (2042, "something", [255, 255, 255], &[[2, 2, 2, 1, 255]], (0.0, 255)),
    (2008, "stax", [255, 255, 0], &[[4, 4, 2, 2, 255]], (0.0, 255)),
    (2011, "SugarZ3ro", [0, 255, 0], &[[2, 2, 1, 2, 255]], (1.0, 255)),
    (2038, "sushiboys", [0, 255, 255], &[[5, 5, 2, 2, 255]], (0.0, 255)),
    (2045, "t3xture", [255, 255, 255], &[[3, 3, 2, 2, 255]], (0.0, 255)),
    (2001, "TenZ", [0, 255, 255], &[[4, 4, 2, 0, 255]], (0.0, 255)),
    (2033, "Twisten", [0, 255, 255], &[[5, 5, 2, 0, 255]], (0.0, 255)),
    (2035, "xms", [0, 255, 0], &[[10, 10, 2, 2, 255]], (0.0, 255)),
    (2004, "yay", [255, 255, 255], &[[0, 0, 1, 0, 255]], (1.0, 255)),
    (2030, "zeek", [255, 255, 255], &[[0, 0, 2, 0, 255]], (1.0, 255)),
    (2041, "zekken", [0, 255, 0], &[[0, 0, 2, 0, 255]], (2.0, 255)),
    (2044, "ZmjjKK", [255, 255, 255], &[[2, 2, 2, 1, 204], [0, 0, 2, 0, 255]], (0.0, 255)),
];
