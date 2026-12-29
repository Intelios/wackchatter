//! Behind everything: the user's picture, the character's light on it, and the dim that keeps words
//! readable.

mod room;
mod softening;
mod weather;

use std::sync::Arc;
use std::time::Duration;

use rune::{Cx, El, Latest, LiveShape, Shape, Tx, Waker, effect, el};
use wackchatter_engine::Effect;

pub use self::room::Room;
use self::softening::{Softened, Wanted};
use crate::app::{App, timers};

/// The two places in the window that `Room` draws in.
const BACKDROP: u32 = 1;
const WASH: u32 = 2;
/// Where something moves over the picture, or over the chat, and in the settings the first of seven.
const BEHIND: u32 = 3;
const FRONT: u32 = 4;
const SAMPLES: u32 = 10;

/// How long one background takes to become another one, in seconds.
const FADE: f32 = 0.45;

/// The picture as it is shown, and the one being made.
#[derive(Default)]
pub struct Backdrop {
    softener: Latest<Softened>,
    shown: Option<Arc<Softened>>,
    /// Until when something that moved over a picture is still seen, after somebody went where there is none.
    leaves: Option<f64>,
    /// Whether something may move on what was on screen until now.
    moved: bool,
    /// Goes up when somebody else's chat is opened, which sends their colour across the room.
    pub switches: u32,
    /// A dot nobody sees. Moving it is how a picture is asked for that has only the weather in it.
    beat: LiveShape,
    beats: u32,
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
        // Also where it isn't seen, or somebody who goes back would wait for it.
        picture: background.picture.clone(),
        blur: background.blur,
    };
    app.backdrop.softener.request_if_changed(&wanted, |wanted| wanted.soften());
    everywhere(BACKDROP).effect_fallback(app.look.theme.background)
}

impl App {
    /// The Co-Creators, the Studio and the Arena have no picture behind them, or a face would be behind what is
    /// written about another.
    fn has_lights_only(&self) -> bool {
        self.is_creating() || self.is_crafting() || self.is_in_arena()
    }

    /// The picture behind what is on screen.
    fn behind(&self) -> Option<&Arc<Softened>> {
        self.backdrop.shown().filter(|_| !self.has_lights_only())
    }

    /// How much is taken off the brightness of what is behind everything.
    pub fn dim(&self) -> f32 {
        // It is somebody's setting for the words over their picture, and there is none over this page.
        let set = self.view.background.dim;
        if self.has_lights_only() { set.min(0.1) } else { set }
    }

    /// What moves over the picture now, and whether it is in front of the chat.
    fn weather(&self) -> Option<(Effect, bool)> {
        let background = &self.view.background;
        let is_seen = !self.has_lights_only() || self.backdrop.moved || self.backdrop.leaves.is_some();
        background.effect.filter(|_| is_seen && !self.still.get()).map(|effect| (effect, background.in_front))
    }

    /// Asks for the next picture of what moves behind a chat. Rain asks for its own: there is one for
    /// every frame of the screen. Says whether there is none any more.
    pub fn move_weather(&mut self, tx: &mut Tx) -> bool {
        let (now, moves) = (tx.clock(), !self.has_lights_only());
        if std::mem::replace(&mut self.backdrop.moved, moves) && !moves {
            self.backdrop.leaves = Some(now + f64::from(FADE));
        }
        let gone = self.backdrop.leaves.take_if(|until| moves || now >= *until).is_some() && !moves;
        if let Some(until) = self.backdrop.leaves {
            tx.wake_at_key(timers::LEAVES, until);
        }
        self.beat(tx);
        gone
    }

    fn beat(&mut self, tx: &mut Tx) {
        let Some(waits) = self.weather().map(|(effect, _)| weather::waits(effect)).filter(|waits| *waits > 0.0) else {
            return;
        };
        if !tx.window_visible() {
            return;
        }
        let Backdrop { beat, beats, .. } = &mut self.backdrop;
        *beats += 1;
        let side = f32::from(u8::from(beats.is_multiple_of(2)));
        beat.set(Shape::new().rect([side, 0.0, 1.0, 1.0], self.look.theme.background.alpha(0.0)));
        tx.wake_after_key(timers::WEATHER, Duration::from_secs_f32(waits));
    }
}

/// What moves, over the picture or over the chat.
pub fn weather(app: &App, in_front: bool) -> Option<El> {
    let (effect, _) = app.weather().filter(|(_, front)| *front == in_front)?;
    let beat = el().absolute(0.0, 0.0).w(2.0).h(1.0).live_shape(&app.backdrop.beat);
    let told = weather::told(effect, 0.0, app.has_lights_only());
    let place = everywhere(if in_front { FRONT } else { BEHIND }).effect_data(told);
    Some(place.key(if in_front { "weather in front" } else { "weather" }).child(beat))
}

/// A small one of an effect, for whoever picks one. Its place has corners this round.
pub fn sample(which: Effect, round: f32) -> El {
    let place = Effect::ALL.iter().position(|one| *one == which).unwrap_or(0) as u32;
    everywhere(SAMPLES + place).effect_data(weather::told(which, round, false))
}

/// Over the chat, and under the island.
pub fn wash() -> El {
    everywhere(WASH)
}

fn everywhere(place: u32) -> El {
    effect(place).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).inert().a11y_hidden()
}
