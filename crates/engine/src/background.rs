//! What is behind everything: the user's picture, or one of those that come with the app.

use std::sync::Arc;

use rune_image::{ImageLimits, Pixels, raster_rgba_contain};
use wackchatter_library::{Library, Settings};

use crate::gallery::Effect;

/// The longest side worth keeping. A picture is softened and dimmed before anybody sees it, so more
/// than this is only memory.
const LONGEST: u32 = 2560;

/// What the ids of those that come with the app begin with.
pub(crate) const BUILT_IN: &str = "builtin:";

/// A picture, and how it is shown.
#[derive(Clone, Debug, Default)]
pub struct Background {
    /// Which one it is, as the settings have it.
    pub name: Option<Arc<str>>,
    pub picture: Option<Pixels>,
    /// Another one is being read. Until then this is the one from before.
    pub comes: bool,
    /// In points.
    pub blur: f32,
    /// How dark it is held, 0 to 1.
    pub dim: f32,
    /// What moves over it, and whether that is in front of the chat.
    pub effect: Option<Effect>,
    pub in_front: bool,
}

impl Background {
    /// Without its picture, which takes a moment.
    pub(crate) fn new(settings: &Settings) -> Self {
        let name = settings.background();
        let effect = || settings.effects()?.get(name?)?.as_str().and_then(Effect::read);
        Self {
            name: name.map(Into::into),
            picture: None,
            comes: name.is_some(),
            blur: settings.background_blur() as f32,
            dim: settings.background_dim() as f32,
            effect: effect().filter(|_| settings.effects_on()),
            in_front: settings.effects_in_front(),
        }
    }
}

/// The picture a library asks for. One that is missing or broken is none.
pub(crate) fn picture(library: &Library, settings: &Settings) -> Option<Pixels> {
    let own;
    let name = settings.background()?;
    let bytes = if let Some(built_in) = built_in(name) {
        built_in
    } else {
        own = std::fs::read(library.background(name.strip_prefix("user:")?)?).ok()?;
        &own
    };
    let (width, height, pixels) = raster_rgba_contain(bytes, LONGEST, LONGEST, ImageLimits::new()).ok()?;
    Some(Pixels::from_rgba(width, height, pixels))
}

macro_rules! built_in {
    ($($id:literal $name:literal,)*) => {
        /// One that comes with the app, by the id the settings have for it.
        pub(crate) fn built_in(id: &str) -> Option<&'static [u8]> {
            match id.strip_prefix(BUILT_IN)? {
                $($id => Some(include_bytes!(concat!("../assets/backgrounds/", $id, ".webp"))),)*
                _ => None,
            }
        }

        /// Their ids and what they are called, in the order 3.3 has them in.
        pub(crate) const BUILT_INS: &[(&str, &str)] = &[$(($id, $name)),*];
    };
}

built_in! {
    "beach-day" "Beach Day",
    "beach-night" "Beach Night",
    "japan-classroom" "Japan Classroom",
    "red-bedroom" "Red Bedroom",
    "japan-university" "Japan University",
    "clean-bedroom" "Clean Bedroom",
    "stargazer" "Stargazer",
    "stormy-lighthouse" "Stormy Lighthouse",
    "lakeside-village" "Lakeside Village",
    "neon-alley" "Neon Alley",
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_picture_that_comes_with_the_app_opens() {
        for (id, _) in BUILT_INS {
            let bytes = built_in(&format!("{BUILT_IN}{id}")).unwrap();
            let (width, height, _) = raster_rgba_contain(bytes, 64, 64, ImageLimits::new()).unwrap();
            assert_eq!((width, height), (64, 36), "{id}");
        }
        assert!(built_in("builtin:../settings.json").is_none() && built_in("beach-day").is_none());
    }
}
