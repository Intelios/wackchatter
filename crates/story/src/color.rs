//! Colour as the eye sees it, for everything that takes a colour from a portrait.
//!
//! Lightness, colourfulness and hue are separate in OKLab, which is what lets a character's colour
//! be made readable, or tint the whole app, without turning into some other colour on the way.

/// Red, green and blue, 0 to 255, fractions allowed.
pub type Rgb = [f64; 3];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lab {
    pub l: f64,
    pub a: f64,
    pub b: f64,
}

/// Lightness 0 to 1, chroma from 0 for grey, and hue in degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Oklch {
    pub l: f64,
    pub c: f64,
    pub h: f64,
}

/// What speech is read against: the surface behind a message.
pub const BEHIND_TEXT: Rgb = [43.0, 43.0, 45.0];

/// `#rrggbb` or `#rgb`, with or without the `#`.
pub fn from_hex(hex: &str) -> Option<Rgb> {
    let hex = crate::js::trim(hex);
    let digits: Vec<u32> =
        hex.strip_prefix('#').unwrap_or(hex).chars().map(|c| c.to_digit(16)).collect::<Option<_>>()?;
    let pair = |high: u32, low: u32| f64::from(high * 16 + low);
    match digits[..] {
        [r, g, b] => Some([pair(r, r), pair(g, g), pair(b, b)]),
        [a, b, c, d, e, f] => Some([pair(a, b), pair(c, d), pair(e, f)]),
        _ => None,
    }
}

/// `#rrggbb`.
pub fn to_hex(rgb: Rgb) -> String {
    let [r, g, b] = rounded(rgb).map(|n| n as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// To whole numbers, which is what a colour is once it is written down.
pub fn rounded(rgb: Rgb) -> Rgb {
    rgb.map(|n| n.clamp(0.0, 255.0).round())
}

fn to_linear(value: f64) -> f64 {
    if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

fn from_linear(value: f64) -> f64 {
    if value <= 0.003_130_8 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 }
}

pub fn to_lab(rgb: Rgb) -> Lab {
    let [r, g, b] = rgb.map(|n| to_linear(n / 255.0));
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    Lab {
        l: 0.210_454_255_3 * l + 0.793_617_785 * m - 0.004_072_046_8 * s,
        a: 1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s,
        b: 0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s,
    }
}

pub fn from_lab(Lab { l, a, b }: Lab) -> Rgb {
    let ll = (l + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
    let mm = (l - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
    let ss = (l - 0.089_484_177_5 * a - 1.291_485_548 * b).powi(3);
    [
        4.076_741_662_1 * ll - 3.307_711_591_3 * mm + 0.230_969_929_2 * ss,
        -1.268_438_004_6 * ll + 2.609_757_401_1 * mm - 0.341_319_396_5 * ss,
        -0.004_196_086_3 * ll - 0.703_418_614_7 * mm + 1.707_614_701 * ss,
    ]
    .map(|n| from_linear(n) * 255.0)
}

pub fn to_oklch(rgb: Rgb) -> Oklch {
    let Lab { l, a, b } = to_lab(rgb);
    Oklch { l, c: a.hypot(b), h: (b.atan2(a).to_degrees() + 360.0) % 360.0 }
}

/// The nearest colour a screen can show, found by making it greyer. The hue stays: cutting each
/// channel off at its limit would shift it.
pub fn from_oklch(Oklch { l, c, h }: Oklch) -> Rgb {
    let (sin, cos) = h.to_radians().sin_cos();
    let at = |chroma: f64| from_lab(Lab { l, a: chroma * cos, b: chroma * sin });
    let shows = |rgb: Rgb| rgb.iter().all(|n| (-0.01..=255.01).contains(n));
    let mut rgb = at(c);
    if !shows(rgb) {
        let (mut low, mut high) = (0.0, c);
        for _ in 0..16 {
            let middle = (low + high) / 2.0;
            if shows(at(middle)) { low = middle } else { high = middle }
        }
        rgb = at(low);
    }
    rounded(rgb)
}

/// How far apart two colours are to read one on the other, from 1 to 21. Text wants 4.5.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let light = |rgb: Rgb| {
        let [r, g, b] = rgb.map(|n| to_linear(n / 255.0));
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The worst contrast anywhere along a gradient: halfway between two readable colours there can be
/// one that isn't.
pub fn gradient_contrast(colors: &[Rgb], behind: Rgb) -> f64 {
    let Some(mut worst) = colors.iter().map(|color| contrast(*color, behind)).reduce(f64::min) else { return 1.0 };
    for pair in colors.windows(2) {
        for step in 1..32 {
            worst = worst.min(contrast(rounded(mix(pair[0], pair[1], f64::from(step) / 32.0)), behind));
        }
    }
    worst
}

pub fn mix(from: Rgb, to: Rgb, amount: f64) -> Rgb {
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * amount)
}

/// The colour `at` of the way along a gradient, 0 to 1, its colours evenly spaced.
pub fn along(colors: &[Rgb], at: f64) -> Option<Rgb> {
    let last = colors.len().checked_sub(1)?;
    let place = at.clamp(0.0, 1.0) * last as f64;
    let index = (place as usize).min(last.saturating_sub(1));
    let next = colors.get(index + 1).copied().unwrap_or(colors[index]);
    Some(mix(colors[index], next, place - index as f64))
}

/// Lifts colours until speech in them can be read, and no further. The hue and the colourfulness
/// stay, so a grey portrait never gets a colour it doesn't have.
pub fn readable(colors: &[Rgb]) -> Vec<Rgb> {
    let solid: Vec<Rgb> = colors
        .iter()
        .map(|color| {
            if contrast(*color, BEHIND_TEXT) >= 4.65 {
                return *color;
            }
            let lch = to_oklch(*color);
            let (mut low, mut high) = (lch.l, 0.98);
            for _ in 0..14 {
                let l = (low + high) / 2.0;
                if contrast(from_oklch(Oklch { l, ..lch }), BEHIND_TEXT) >= 4.65 { high = l } else { low = l }
            }
            from_oklch(Oklch { l: high, ..lch })
        })
        .collect();
    let original: Vec<Oklch> = solid.iter().map(|color| to_oklch(*color)).collect();
    let mut result = solid;
    for lift in 1..=32 {
        if result.is_empty() || gradient_contrast(&result, BEHIND_TEXT) >= 4.5 {
            break;
        }
        let lifted = |lch: &Oklch| from_oklch(Oklch { l: (lch.l + f64::from(lift) * 0.015).min(0.98), ..*lch });
        result = original.iter().map(lifted).collect();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex() {
        assert_eq!(from_hex("#ff8000"), Some([255.0, 128.0, 0.0]));
        assert_eq!(from_hex(" 0F8 "), Some([0.0, 255.0, 136.0]));
        for bad in ["", "#", "#ff80", "#ff80000", "#ggg", "red"] {
            assert_eq!(from_hex(bad), None, "{bad}");
        }
    }

    #[test]
    fn there_and_back() {
        for rgb in [[255.0, 0.0, 0.0], [12.0, 200.0, 99.0], [0.0; 3], [255.0; 3], [43.0, 43.0, 45.0]] {
            assert_eq!(from_oklch(to_oklch(rgb)), rgb);
        }
    }

    #[test]
    fn an_impossible_colour_keeps_its_hue() {
        let wanted = Oklch { l: 0.7, c: 0.4, h: 150.0 };
        let shown = to_oklch(from_oklch(wanted));
        assert!((shown.h - 150.0).abs() < 1.0 && shown.c < 0.4, "{shown:?}");
    }

    #[test]
    fn speech_can_be_read() {
        let dark = [[20.0, 20.0, 90.0], [90.0, 10.0, 10.0]];
        let lifted = readable(&dark);
        assert!(gradient_contrast(&lifted, BEHIND_TEXT) >= 4.5);
        assert!((to_oklch(lifted[0]).h - to_oklch(dark[0]).h).abs() < 3.0);
        assert_eq!(readable(&[[240.0, 230.0, 220.0]]), [[240.0, 230.0, 220.0]], "already fine");
        assert!(readable(&[]).is_empty());
    }

    #[test]
    fn along_a_gradient() {
        let colors = [[0.0; 3], [100.0; 3], [200.0; 3]];
        assert_eq!(
            [-1.0, 0.0, 0.25, 0.5, 1.0, 2.0].map(|at| along(&colors, at).unwrap()[0]),
            [0.0, 0.0, 50.0, 100.0, 200.0, 200.0]
        );
        assert_eq!(along(&colors[..1], 0.7), Some([0.0; 3]));
        assert_eq!(along(&[], 0.5), None);
    }
}
