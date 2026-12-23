//! Whose model something is: the logos WackCore has, as icons.
//!
//! They are the trademarks of their owners, and say who made a model. Most were drawn by Lobe Icons,
//! whose licence comes with the app.

use std::sync::LazyLock;

use rune::{El, Icon};
use wackchatter_engine::models::{Brand, Ground};

use crate::icons;
use crate::theme::Theme;

static LOGOS: LazyLock<Vec<Icon>> =
    LazyLock::new(|| Brand::ALL.iter().map(|brand| Icon::svg(brand.name(), brand.svg(Ground::Dark))).collect());

/// The logo of whoever made a model, or a plain sign for one that nobody knows.
pub fn logo(brand: Option<Brand>, size: f32, theme: &Theme) -> El {
    let known = brand.and_then(|brand| Brand::ALL.iter().position(|one| *one == brand));
    match known {
        // The black ones take the colour of the text around them.
        Some(at) => rune::icon(&LOGOS[at], size).color(theme.text),
        None => icons::icon(&icons::CHIP, size, theme.muted),
    }
}
