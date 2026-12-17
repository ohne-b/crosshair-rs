use slint::Image;

// Slint draws static SVGs. Sample crypto-tip-ts's copy-tick keyframes with
// their CSS cubic-bezier(.36, 0, .24, 1) easing between each pair of stops.
fn ease(ms: f32, start: f32, end: f32) -> f32 {
    if ms <= start {
        return 0.;
    }
    if ms >= end {
        return 1.;
    }
    let x = (ms - start) / (end - start);
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..12 {
        let t = (lo + hi) / 2.;
        let u = 1. - t;
        if 3. * t * u * (0.36 * u + 0.24 * t) + t * t * t < x {
            lo = t;
        } else {
            hi = t;
        }
    }
    lo * lo * (3. - 2. * lo)
}

pub(crate) fn frame(ms: i32) -> Image {
    let ms = ms as f32;
    let back = ease(ms, 0., 135.);
    let first = ease(ms, 0., 180.);
    let last = ease(ms, 180., 300.);
    let turn = ease(ms, 0., 300.);
    let svg = include_str!("../../../../assets/icons/copy-tick.svg");
    let (header, rest) = svg.split_once("<style>").unwrap();
    let (_, shapes) = rest.split_once("</style>").unwrap();
    let shapes = shapes
        .replace("<path ", &format!(
            r#"<path opacity="{}" stroke-dasharray="{} 32" stroke-dashoffset="{}" "#,
            1. - ease(ms, 54., 135.), 28. * (1. - back), -13. * back
        ))
        .replace(r#"rx="3""#, &format!(
            r#"rx="{}" stroke-dasharray="{} 60" stroke-dashoffset="{}" transform="translate({} {}) rotate({} 8 22)""#,
            3. * (1. - turn), 51. - 29.5 * first - 0.5 * last, -27.5 * first - 0.5 * last,
            1.5 * turn, -5. * turn, -45. * turn
        ));
    Image::load_from_svg_data(format!("{header}{shapes}").as_bytes()).unwrap_or_default()
}
