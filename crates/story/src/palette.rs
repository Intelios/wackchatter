//! The colours of a portrait, and what each speaker's settings make of them.

use std::collections::HashMap;

use crate::color::{self, Lab, Rgb, to_lab, to_oklch};

/// A portrait's own colours, the main one first and three at most. Never brightened: that is for
/// whoever puts text in them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Palette {
    pub colors: Vec<Rgb>,
    /// More to choose from, by hand.
    pub candidates: Vec<Rgb>,
}

#[derive(Clone)]
struct Region {
    mass: f64,
    weight: f64,
    edge: f64,
    rgb: Rgb,
    lab: Lab,
}

fn distance(a: Lab, b: Lab) -> f64 {
    (a.l - b.l).hypot(a.a - b.a).hypot(a.b - b.b)
}

impl Region {
    fn merge(&mut self, other: &Self) {
        let mass = self.mass + other.mass;
        self.rgb = std::array::from_fn(|i| (self.rgb[i] * self.mass + other.rgb[i] * other.mass) / mass);
        self.mass = mass;
        self.weight += other.weight;
        self.edge += other.edge;
        self.lab = to_lab(self.rgb);
    }
}

impl Palette {
    /// Reads a small picture, four bytes to a pixel. The middle counts for more than the edges,
    /// which are usually scenery, but nothing is ruled out: no attempt is made to find the person.
    pub fn of(pixels: &[u8], width: usize, height: usize) -> Option<Self> {
        let (pixels, rest) = pixels.as_chunks::<4>();
        if width == 0 || height == 0 || !rest.is_empty() || pixels.len() != width * height {
            return None;
        }
        let mut histogram: HashMap<u16, Region> = HashMap::new();
        let mut total = 0.0;
        for (i, pixel) in pixels.iter().enumerate() {
            let alpha = f64::from(pixel[3]) / 255.0;
            if alpha < 0.125 {
                continue;
            }
            let x = (i % width) as f64 / (width - 1).max(1) as f64;
            let y = (i / width) as f64 / (height - 1).max(1) as f64;
            let radius = (x * 2.0 - 1.0).powi(2) + ((y - 0.46) * 2.0).powi(2);
            let outside = !(0.14..=0.86).contains(&x) || !(0.1..=0.9).contains(&y);
            let region = Region {
                mass: alpha,
                weight: alpha * (0.25 + (-2.5 * radius).exp()),
                edge: if outside { alpha } else { 0.0 },
                rgb: [f64::from(pixel[0]), f64::from(pixel[1]), f64::from(pixel[2])],
                lab: Lab::default(),
            };
            let key = u16::from(pixel[0] >> 4) << 8 | u16::from(pixel[1] >> 4) << 4 | u16::from(pixel[2] >> 4);
            histogram.entry(key).and_modify(|known| known.merge(&region)).or_insert(region);
            total += alpha;
        }

        // The commonest first, so that the result doesn't depend on which way the picture is read.
        let mut seeds: Vec<_> = histogram.into_iter().collect();
        seeds.sort_by(|a, b| b.1.mass.total_cmp(&a.1.mass).then(a.0.cmp(&b.0)));
        let mut clusters: Vec<Region> = Vec::new();
        for (_, mut region) in seeds {
            region.lab = to_lab(region.rgb);
            let near = clusters.iter().map(|cluster| distance(region.lab, cluster.lab)).enumerate();
            let nearest = near.reduce(|best, next| if next.1 < best.1 { next } else { best });
            match nearest {
                Some((i, delta)) if delta < 0.065 || clusters.len() >= 24 => clusters[i].merge(&region),
                _ => clusters.push(region),
            }
        }

        let mut scored: Vec<_> = clusters
            .into_iter()
            .filter(|region| region.mass >= f64::max(1.0, total * 0.0125))
            .map(|region| {
                let chroma = region.lab.a.hypot(region.lab.b);
                let inside = f64::max(0.18, 1.0 - 1.6 * region.edge / region.mass);
                (region.weight.sqrt() * (0.18 + 4.0 * chroma) * inside, region)
            })
            .collect();
        let whole = |region: &Region| color::rounded(region.rgb).map(|n| n as u8);
        scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(whole(&a.1).cmp(&whole(&b.1))));

        let mut candidates: Vec<Region> = Vec::new();
        for (_, region) in scored {
            if candidates.iter().all(|other| distance(region.lab, other.lab) >= 0.075) {
                candidates.push(region);
            }
            if candidates.len() == 6 {
                break;
            }
        }
        let candidates: Vec<Rgb> = candidates.iter().map(|region| color::rounded(region.rgb)).collect();
        let mut colors: Vec<Rgb> = Vec::new();
        for candidate in &candidates {
            let next = to_oklch(*candidate);
            let distinct = colors.iter().all(|color| {
                let previous = to_oklch(*color);
                if next.c < 0.025 && previous.c < 0.025 {
                    return false;
                }
                let turn = ((next.h - previous.h + 540.0) % 360.0 - 180.0).abs();
                turn >= 20.0 || (next.c - previous.c).abs() >= 0.055
            });
            if distinct {
                colors.push(*candidate);
            }
            if colors.len() == 3 {
                break;
            }
        }
        (!colors.is_empty()).then_some(Self { colors, candidates })
    }
}

/// How one thing takes a speaker's colours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Treatment {
    Off,
    #[default]
    Solid,
    Gradient,
}

/// What somebody chose for a speaker. Whoever has chosen nothing gets [`Choice::default`].
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub aura: Treatment,
    pub speech: Treatment,
    /// Their own colours, or `None` to follow the portrait.
    pub colors: Option<Vec<Rgb>>,
}

impl Default for Choice {
    fn default() -> Self {
        Self { aura: Treatment::Solid, speech: Treatment::Solid, colors: None }
    }
}

/// How a speaker's words between quotes are coloured.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Speech {
    /// Like the rest of the message.
    Plain,
    /// In the app's own colour for it, since this speaker has none.
    #[default]
    Theirs,
    /// One colour, or a gradient of several from left to right.
    Colors(Vec<Rgb>),
}

/// The colours a speaker ends up with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpeakerColors {
    /// What their light in the room is made of, the main colour first. Empty for nobody in
    /// particular.
    pub aura: Vec<Rgb>,
    pub speech: Speech,
}

impl SpeakerColors {
    /// `coloured` is the switch for speech as a whole. The light doesn't depend on it.
    pub fn new(coloured: bool, choice: &Choice, portrait: Option<&Palette>) -> Self {
        let colors = match (&choice.colors, portrait) {
            (Some(colors), _) => colors.as_slice(),
            (None, Some(portrait)) => portrait.colors.as_slice(),
            (None, None) => &[],
        };
        let first = |treatment| if treatment == Treatment::Gradient { colors } else { &colors[..colors.len().min(1)] };
        let speech = if !coloured || choice.speech == Treatment::Off {
            Speech::Plain
        } else {
            let mut speech = first(choice.speech).to_vec();
            // Colours somebody picked are used as picked. Only a portrait's are made readable.
            if choice.colors.is_none() {
                speech = color::readable(&speech);
            }
            // A gradient from a colour to itself is that colour.
            if speech.iter().all(|color| *color == speech[0]) {
                speech.truncate(1);
            }
            if speech.is_empty() { Speech::Theirs } else { Speech::Colors(speech) }
        };
        Self { aura: first(choice.aura).to_vec(), speech }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgb = [220.0, 60.0, 60.0];
    const NAVY: Rgb = [20.0, 20.0, 90.0];

    fn portrait() -> Palette {
        Palette { colors: vec![NAVY, RED], candidates: Vec::new() }
    }

    fn colors(colors: &[Rgb]) -> Speech {
        Speech::Colors(colors.to_vec())
    }

    #[test]
    fn a_portrait_lends_its_colours_and_speech_stays_readable() {
        let solid = SpeakerColors::new(true, &Choice::default(), Some(&portrait()));
        assert_eq!(solid, SpeakerColors { aura: vec![NAVY], speech: Speech::Colors(color::readable(&[NAVY])) });
        let gradient = Choice { aura: Treatment::Gradient, speech: Treatment::Gradient, colors: None };
        let gradient = SpeakerColors::new(true, &gradient, Some(&portrait()));
        assert_eq!(
            gradient,
            SpeakerColors { aura: vec![NAVY, RED], speech: Speech::Colors(color::readable(&[NAVY, RED])) }
        );
    }

    #[test]
    fn picked_colours_are_used_as_they_are() {
        let choice = |speech| Choice { aura: Treatment::Solid, speech, colors: Some(vec![NAVY, RED]) };
        let speech = |coloured, treatment| SpeakerColors::new(coloured, &choice(treatment), Some(&portrait())).speech;
        assert_eq!(speech(true, Treatment::Solid), colors(&[NAVY]));
        assert_eq!(speech(true, Treatment::Gradient), colors(&[NAVY, RED]));
        assert_eq!(speech(true, Treatment::Off), Speech::Plain);
        assert_eq!(speech(false, Treatment::Gradient), Speech::Plain);
        let same = Choice { colors: Some(vec![RED, RED]), ..choice(Treatment::Gradient) };
        assert_eq!(SpeakerColors::new(true, &same, None).speech, colors(&[RED]));
        assert_eq!(SpeakerColors::new(false, &choice(Treatment::Off), None).aura, [NAVY], "the light stays");
    }

    #[test]
    fn nobody_in_particular() {
        assert_eq!(SpeakerColors::new(true, &Choice::default(), None), SpeakerColors::default());
        assert_eq!(Palette::of(&[], 0, 0), None);
        assert_eq!(Palette::of(&[0; 16], 2, 2), None, "nothing to see through");
        assert_eq!(Palette::of(&[0; 15], 2, 2), None);
    }
}
