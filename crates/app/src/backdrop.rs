//! Behind everything: the user's picture, the character's light on it, and the dim that keeps words
//! readable.

mod room;
mod softening;

use std::sync::Arc;

use rune::{Cx, El, Latest, Waker, effect};

pub use self::room::Room;
use self::softening::{Softened, Wanted};
use crate::app::App;

/// The two places in the window that `Room` draws in.
const BACKDROP: u32 = 1;
const WASH: u32 = 2;

/// The picture as it is shown, and the one being made.
#[derive(Default)]
pub struct Backdrop {
    softener: Latest<Softened>,
    shown: Option<Arc<Softened>>,
    /// Goes up when somebody else's chat is opened, which sends their colour across the room.
    pub switches: u32,
}

impl Backdrop {
    pub fn start(&self, wake: Waker) {
        self.softener.set_waker(wake);
    }

    /// Takes a finished picture, and says whether there was one.
    pub fn poll(&mut self) -> bool {
        let Some(finished) = self.softener.take() else { return false };
        self.shown = Some(Arc::new(finished));
        true
    }

    fn shown(&self) -> Option<&Arc<Softened>> {
        self.shown.as_ref().filter(|picture| !picture.pixels.is_empty())
    }

    /// Whether a picture is still being made.
    pub fn is_busy(&self) -> bool {
        self.softener.is_busy()
    }
}

pub fn view(app: &App, cx: &Cx<App>) -> El {
    let background = &app.view.background;
    let wanted = Wanted {
        window: cx.window_size(),
        scale: cx.env().scale,
        picture: background.picture.clone(),
        blur: background.blur,
    };
    app.backdrop.softener.request_if_changed(&wanted, |wanted| wanted.soften());
    everywhere(BACKDROP).effect_fallback(app.look.theme.background)
}

/// Over the chat, and under the island.
pub fn wash() -> El {
    everywhere(WASH)
}

fn everywhere(place: u32) -> El {
    effect(place).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).inert().a11y_hidden()
}
