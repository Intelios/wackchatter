//! What is behind everything: the user's picture, or one of those that come with the app.

use rune_image::{ImageLimits, Pixels, raster_rgba_contain};
use wackchatter_library::{Library, Settings};

/// The longest side worth keeping. A picture is softened and dimmed before anybody sees it, so more
/// than this is only memory.
const LONGEST: u32 = 2560;

/// A picture, and how it is shown.
#[derive(Clone, Debug, Default)]
pub struct Background {
    pub picture: Option<Pixels>,
    /// In points.
    pub blur: f32,
    /// How dark it is held, 0 to 1.
    pub dim: f32,
}

impl Background {
    /// Without its picture, which takes a moment.
    pub(crate) fn new(settings: &Settings) -> Self {
        Self { picture: None, blur: settings.background_blur() as f32, dim: settings.background_dim() as f32 }
    }
}

/// The picture a library asks for. One that is missing or broken is none.
pub(crate) fn picture(library: &Library, settings: &Settings) -> Option<Pixels> {
    let own;
    let bytes = match settings.background()?.split_once(':')? {
        ("builtin", id) => built_in(id)?,
        ("user", name) => {
            own = std::fs::read(library.background(name)?).ok()?;
            &own
        }
        _ => return None,
    };
    let (width, height, pixels) = raster_rgba_contain(bytes, LONGEST, LONGEST, ImageLimits::new()).ok()?;
    Some(Pixels::from_rgba(width, height, pixels))
}

macro_rules! built_in {
    ($($id:literal)*) => {
        fn built_in(id: &str) -> Option<&'static [u8]> {
            match id {
                $($id => Some(include_bytes!(concat!("../assets/backgrounds/", $id, ".webp"))),)*
                _ => None,
            }
        }

        #[cfg(test)]
        const BUILT_IN: &[&str] = &[$($id),*];
    };
}

built_in! {
    "beach-day" "beach-night" "japan-classroom" "red-bedroom" "japan-university" "clean-bedroom" "stargazer"
    "stormy-lighthouse" "lakeside-village" "neon-alley"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_picture_that_comes_with_the_app_opens() {
        for id in BUILT_IN {
            let (width, height, _) = raster_rgba_contain(built_in(id).unwrap(), 64, 64, ImageLimits::new()).unwrap();
            assert_eq!((width, height), (64, 36), "{id}");
        }
        assert!(built_in("../settings.json").is_none());
    }
}
