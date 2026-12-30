//! The look: every colour comes from who is on screen.
//!
//! Colours are made in OKLCH from a hue and how vivid it is, so each surface keeps the same
//! lightness whoever it is for, and text on it stays as easy to read. A grey character makes a grey
//! app.

use rune::{Color, Easing, Family, TextStyle, oklcha};
use wackchatter_story::color::{Rgb, to_oklch};

/// Names and titles.
/// What the file calls itself. Asked for any other name, Rune says nothing and uses Instrument Sans.
pub const DISPLAY: Family = Family::Named("Bricolage Grotesque 96pt ExtraBold");

/// How wide a chat's column gets.
pub const COLUMN: f32 = 740.0;
/// 3.x gives every small text this much room, and message text more.
pub const LEADING: f32 = 1.5;

/// A colour as the theme takes it: which one, and how much of it, from 0 for grey to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tint {
    pub hue: f32,
    pub chroma: f32,
}

impl Tint {
    /// Nobody's: a quiet blue-grey.
    pub const NONE: Self = Self { hue: 265.0, chroma: 0.12 };

    fn of(color: Option<&Rgb>) -> Self {
        /// The chroma at which something counts as fully coloured.
        const FULL: f64 = 0.12;
        let Some(color) = color else { return Self::NONE };
        let lch = to_oklch(*color);
        Self { hue: lch.h as f32, chroma: f64::min(1.0, lch.c / FULL) as f32 }
    }

    /// The three lights in the backdrop. One colour turns a little for each, and a gradient brings
    /// its own.
    pub fn lights(colors: &[Rgb]) -> [Self; 3] {
        let first = Self::of(colors.first());
        match colors {
            [] | [_] => [first, Self { hue: first.hue + 34.0, ..first }, Self { hue: first.hue - 28.0, ..first }],
            [one, two] => [first, Self::of(Some(two)), Self::of(Some(one))],
            [_, two, three, ..] => [first, Self::of(Some(two)), Self::of(Some(three))],
        }
    }

    /// This much of the way to another, round the wheel by the shorter side.
    pub fn toward(self, to: Self, share: f32) -> Self {
        let turn = (to.hue - self.hue + 180.0).rem_euclid(360.0) - 180.0;
        Self { hue: self.hue + turn * share, chroma: self.chroma + (to.chroma - self.chroma) * share }
    }

    pub fn at(self, lightness: f32, chroma: f32, alpha: f32) -> Color {
        oklcha(lightness, chroma * self.chroma, self.hue, alpha)
    }
}

/// The colour of somebody who isn't in the scene, from theirs with the main one first.
pub fn tint(colors: &[Rgb]) -> Tint {
    Tint::of(colors.first())
}

/// Every colour on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub character: Tint,
    pub you: Tint,
    /// Behind everything.
    pub background: Color,
    /// The island, and what opens out of it.
    pub island: Color,
    pub island_edge: Color,
    /// What floats over the page and isn't the island.
    pub solid: Color,
    pub raised: Color,
    pub hover: Color,
    pub line: Color,
    pub line_strong: Color,
    pub text: Color,
    /// What messages are written in.
    pub soft: Color,
    pub muted: Color,
    pub faint: Color,
    pub accent: Color,
    pub accent_soft: Color,
    pub accent_line: Color,
    /// What is written on the accent.
    pub accent_ink: Color,
    /// Speech of a character who has no colour of their own.
    pub speech: Color,
    pub me: Color,
    pub me_soft: Color,
    pub me_line: Color,
    pub me_ink: Color,
    pub danger: Color,
    pub danger_soft: Color,
    pub danger_line: Color,
    /// Under a word that is right by itself, and wrong where it stands.
    pub odd: Color,
    /// Lore that went into a reply.
    pub lore: Color,
    pub lore_soft: Color,
    pub lore_line: Color,
    /// Lore that was left out.
    pub skip: Color,
    pub skip_soft: Color,
    pub selection: Color,
    /// Over the picture, before the dim is applied.
    pub scrim: Color,
    /// Cards put speech in backticks as often as code, so it gets a colour of its own.
    pub code: Color,
    pub code_back: Color,
    pub code_block: Color,
    /// A browser's own colour for one on a dark page, which 3.x never changed.
    pub link: Color,
    /// The backdrop's three lights.
    pub lights: [Tint; 3],
    /// Behind what you write, if you have more than one colour.
    pub your_lights: Option<[Color; 3]>,
}

impl Theme {
    /// From the character's colours, and those of who you are, the main one first in each.
    pub fn new(character: &[Rgb], persona: &[Rgb]) -> Self {
        let lights = Tint::lights(character);
        let (character, you) = (lights[0], Tint::of(persona.first()));
        let white = |alpha| oklcha(1.0, 0.0, 0.0, alpha);
        let black = |alpha| oklcha(0.0, 0.0, 0.0, alpha);
        Self {
            background: character.at(0.15, 0.02, 1.0),
            island: character.at(0.095, 0.012, 1.0),
            island_edge: white(0.07),
            solid: character.at(0.19, 0.03, 0.96),
            raised: character.at(0.26, 0.035, 0.62),
            hover: character.at(0.32, 0.045, 0.6),
            line: character.at(0.6, 0.06, 0.16),
            line_strong: character.at(0.66, 0.08, 0.32),
            text: character.at(0.96, 0.01, 1.0),
            soft: character.at(0.86, 0.02, 1.0),
            muted: character.at(0.76, 0.025, 1.0),
            faint: character.at(0.66, 0.025, 1.0),
            accent: character.at(0.77, 0.15, 1.0),
            accent_soft: character.at(0.77, 0.15, 0.16),
            accent_line: character.at(0.77, 0.15, 0.42),
            accent_ink: character.at(0.2, 0.06, 1.0),
            speech: character.at(0.83, 0.13, 1.0),
            me: you.at(0.85, 0.11, 1.0),
            me_soft: you.at(0.85, 0.11, 0.16),
            me_line: you.at(0.85, 0.11, 0.45),
            me_ink: you.at(0.22, 0.05, 1.0),
            danger: oklcha(0.74, 0.15, 30.0, 1.0),
            danger_soft: oklcha(0.74, 0.15, 30.0, 0.1),
            danger_line: oklcha(0.74, 0.15, 30.0, 0.38),
            odd: oklcha(0.83, 0.15, 82.0, 1.0),
            lore: oklcha(0.84, 0.11, 150.0, 1.0),
            lore_soft: oklcha(0.8, 0.11, 150.0, 0.14),
            lore_line: oklcha(0.8, 0.11, 150.0, 0.5),
            skip: oklcha(0.84, 0.1, 70.0, 1.0),
            skip_soft: oklcha(0.8, 0.1, 70.0, 0.12),
            selection: character.at(0.77, 0.15, 0.3),
            scrim: character.at(0.08, 0.012, 1.0),
            code: Color::srgb(0x51_a0_de),
            code_back: black(0.45),
            code_block: black(0.3),
            link: Color::srgb(0x9e_9e_ff),
            your_lights: (persona.len() > 1).then(|| {
                let [first, second, third] = Tint::lights(persona);
                [first.at(0.62, 0.19, 0.22), second.at(0.56, 0.17, 0.22), third.at(0.52, 0.16, 0.22)]
            }),
            lights,
            character,
            you,
        }
    }

    /// How dark or light it is behind something in the margin. 3.x doesn't make this one greyer for a
    /// grey character.
    pub fn under(&self, alpha: f32) -> Color {
        oklcha(0.5, 0.02, self.character.hue, alpha)
    }

    /// The round thing behind a face, or in place of one.
    pub fn orb(&self, yours: bool) -> [(f32, Color); 3] {
        let tint = if yours { self.you } else { self.character };
        [(0.0, tint.at(0.9, 0.09, 1.0)), (0.46, tint.at(0.66, 0.17, 1.0)), (1.0, tint.at(0.34, 0.11, 1.0))]
    }

    pub fn orb_ink(&self, yours: bool) -> Color {
        (if yours { self.you } else { self.character }).at(0.2, 0.06, 1.0)
    }
}

/// 3.x's curve for nearly everything that moves.
pub const GLIDE: Easing = Easing::cubic(0.32, 0.72, 0.0, 1.0);
/// The one that is quicker to start with.
pub const SETTLE: Easing = Easing::cubic(0.22, 1.0, 0.36, 1.0);

/// Everyday text.
pub const fn body(size: f32, weight: f32) -> TextStyle {
    TextStyle { line_height: size * LEADING, ..TextStyle::new(size, weight) }
}

/// Names and titles.
pub const fn display(size: f32, weight: f32) -> TextStyle {
    TextStyle { family: DISPLAY, line_height: size * LEADING, ..TextStyle::new(size, weight) }
}

/// What is typed as it stands: commands, macros, numbers of tokens.
pub const fn mono(size: f32) -> TextStyle {
    TextStyle { family: Family::Mono, line_height: size * LEADING, ..TextStyle::new(size, 400.0) }
}

/// A colour that somebody picked, or that a portrait gave.
pub fn solid(color: Rgb) -> Color {
    let [r, g, b] = color.map(|n| n.round().clamp(0.0, 255.0) as u8);
    Color::srgb_u8(r, g, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_is_a_quiet_grey() {
        let theme = Theme::new(&[], &[]);
        assert_eq!((theme.character, theme.you), (Tint::NONE, Tint::NONE));
    }

    #[test]
    fn a_grey_portrait_makes_a_grey_app() {
        let grey = Tint::of(Some(&[128.0; 3]));
        assert!(grey.chroma < 0.001, "{grey:?}");
        let vivid = Tint::of(Some(&[255.0, 0.0, 60.0]));
        assert_eq!(vivid.chroma, 1.0);
    }

    #[test]
    fn a_colour_turns_the_short_way_round() {
        let (pink, red) = (Tint { hue: 350.0, chroma: 1.0 }, Tint { hue: 20.0, chroma: 0.5 });
        assert_eq!(pink.toward(red, 0.5), Tint { hue: 365.0, chroma: 0.75 });
        assert_eq!(red.toward(pink, 1.0), Tint { hue: -10.0, chroma: 1.0 });
    }

    #[test]
    fn a_gradient_lights_the_room_with_its_own_colours() {
        let (red, blue) = ([220.0, 40.0, 40.0], [40.0, 60.0, 220.0]);
        let [first, second, third] = Tint::lights(&[red, blue]);
        assert_eq!((first, second, third), (Tint::of(Some(&red)), Tint::of(Some(&blue)), Tint::of(Some(&red))));
        let [first, second, _] = Tint::lights(&[red]);
        assert_eq!(second.hue - first.hue, 34.0);
    }
}
