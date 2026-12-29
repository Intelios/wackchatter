//! Portraits: the round picture of whoever is speaking, or their initial on a soft orb.

use rune::{Color, El, Shadow, SurfaceFit, el, oklcha, text};
use wackchatter_engine::{Portrait, Speaker};

use crate::theme::{Theme, display};

/// How big a circle is, and the letter in it.
#[derive(Clone, Copy, Debug)]
pub struct Size {
    pub across: f32,
    pub letter: f32,
}

impl Size {
    pub const SMALL: Self = Self { across: 30.0, letter: 14.0 };
    /// Beside a message.
    pub const MEDIUM: Self = Self { across: 40.0, letter: 17.0 };
    /// On the cover.
    pub const COVER: Self = Self { across: 80.0, letter: 34.0 };
}

/// `name` is only for the letter, when there is no picture.
pub fn face(theme: &Theme, portrait: Option<&Portrait>, name: &str, yours: bool, size: Size) -> El {
    let round = el().size(size.across, size.across).radius(size.across / 2.0);
    match portrait {
        Some(portrait) => round.pixels_fit(&portrait.picture, SurfaceFit::Fill),
        None => orb(round, theme, name, yours, size),
    }
}

/// A tile with somebody's picture, or with their initial on the app's own colour.
pub fn tile(theme: &Theme, who: &Speaker, across: f32, radius: f32, letter: f32) -> El {
    let tile = el().size(across, across).radius(radius);
    match who.portrait.as_deref() {
        Some(portrait) => tile.pixels_fit(&portrait.picture, SurfaceFit::Fill),
        None => {
            let letter = text(initial(&who.name)).font(display(letter, 700.0)).color(theme.accent);
            tile.center().fill(theme.accent_soft).child(letter)
        }
    }
}

fn orb(round: El, theme: &Theme, name: &str, yours: bool, size: Size) -> El {
    /// Where the light falls.
    const LIGHT: [f32; 2] = [0.32, 0.28];
    // A CSS circle reaches the farthest corner.
    let reach = size.across * f32::hypot(1.0 - LIGHT[0], 1.0 - LIGHT[1]);
    let rim = Shadow { spread: 1.0, color: oklcha(1.0, 0.0, 0.0, 0.14), inset: true, ..Shadow::default() };
    round
        .fill(Color::TRANSPARENT)
        .radial_gradient(LIGHT, reach, theme.orb(yours))
        .box_shadow(rim)
        .center()
        .child(text(initial(name)).font(display(size.letter, 750.0)).color(theme.orb_ink(yours)))
}

fn initial(name: &str) -> String {
    name.trim().chars().next().map_or_else(|| "?".into(), |first| first.to_uppercase().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_initial_is_the_first_letter() {
        assert_eq!(initial("  mira vale"), "M");
        assert_eq!(initial("élan"), "É");
        assert_eq!(initial("   "), "?");
    }
}
