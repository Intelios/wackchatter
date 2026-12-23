//! What the window knows: the engine's newest snapshot, and what is open, unfolded or picked.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use jiff::Zoned;
use rune::{Cx, Tx, Waker};
use wackchatter_engine::{Act, Command, Engine, Folders, Speaker, View};
use wackchatter_story::color::Rgb;

use crate::backdrop::Backdrop;
use crate::chat::{Plan, Turn, Way};
use crate::dates::Dates;
use crate::theme::Theme;

/// Everything drawn is drawn in one of these.
#[derive(Debug)]
pub struct Look {
    pub theme: Theme,
    /// Different for every look, so what was drawn in another can be told apart.
    pub revision: u64,
}

pub struct App {
    engine: Option<Engine>,
    /// The number of the view below.
    seen: u64,
    pub view: View,
    pub look: Look,
    pub backdrop: Backdrop,
    /// The chat as a list.
    pub plan: Plan,
    /// How wide its column was when it was last drawn.
    pub width: Cell<f32>,
    pub dates: RefCell<Dates>,
    /// Messages whose reasoning is unfolded.
    pub unfolded: HashSet<Arc<str>>,
    /// The message another take was asked for, and the one it showed.
    turning: Option<(Arc<str>, usize)>,
    /// The last message that got one, which comes in from its side.
    pub turned: Option<(Arc<str>, Turn)>,
    /// The list of chats is open.
    pub picking: bool,
}

impl App {
    pub fn new() -> Self {
        Self {
            engine: None,
            seen: 0,
            view: View::default(),
            look: Look { theme: Theme::new(&[], &[]), revision: 0 },
            backdrop: Backdrop::default(),
            plan: Plan::default(),
            width: Cell::new(0.0),
            dates: RefCell::new(Dates::new(&Zoned::now(), None, true)),
            unfolded: HashSet::new(),
            turning: None,
            turned: None,
            picking: false,
        }
    }

    /// Starts the engine, on a library if there is one.
    pub fn start(&mut self, library: Option<PathBuf>, folders: Folders, wake: Waker) {
        self.backdrop.start(Arc::clone(&wake));
        self.plan.start(Arc::clone(&wake));
        let engine = Engine::start(folders, move || wake());
        if let Some(root) = library {
            engine.send(Command::OpenLibrary(root));
        }
        self.engine = Some(engine);
    }

    pub fn send(&self, command: Command) {
        if let Some(engine) = &self.engine {
            engine.send(command);
        }
    }

    /// Does something in the chat on screen.
    pub fn act(&self, act: Act) {
        if let Some(chat) = &self.view.chat {
            self.send(Command::Chat { chat: Arc::clone(&chat.chat), act });
        }
    }

    /// Takes whatever other threads have finished, and says whether there was anything.
    pub fn poll(&mut self, tx: &mut Tx) -> bool {
        let mut changed = self.plan.poll();
        if let Some((number, view)) = self.engine.as_ref().and_then(|engine| engine.newer(self.seen)) {
            self.seen = number;
            let turns = self.turns();
            self.show(view);
            if self.turns() != turns {
                // Rune moves nothing on its own for news from another thread. Asked for motion and
                // then for none, it moves what enters even so, and that is only the new words.
                tx.animated();
                tx.instant();
            }
            changed = true;
        }
        self.backdrop.poll() || changed
    }

    pub fn show(&mut self, view: View) {
        let (now, before) = (view.chat.as_ref(), self.view.chat.as_ref());
        if now.map(|chat| &chat.chat) != before.map(|chat| &chat.chat) {
            self.unfolded.clear();
            (self.turning, self.turned) = (None, None);
        }
        if let Some((message, from)) = &self.turning
            && let Some(row) = now.and_then(|chat| chat.rows.iter().rfind(|row| row.id == *message))
            && row.swipe != *from
        {
            let way = if row.swipe > *from { Way::Next } else { Way::Previous };
            let count = self.turns() + 1;
            // Another take has other thoughts.
            self.unfolded.remove(message);
            self.turned = Some((Arc::clone(message), Turn { count, way }));
            self.turning = None;
        }
        if let (Some(now), Some(before)) = (now, before)
            && now.card != before.card
        {
            self.backdrop.switches += 1;
        }
        self.view = view;
        self.plan.show(self.view.chat.as_ref());
        let chat = self.view.chat.as_ref();
        let light = |speaker: &Arc<Speaker>| -> Vec<Rgb> { speaker.colors.aura.clone() };
        let character = chat.map(|chat| light(&chat.character)).unwrap_or_default();
        let you = chat.and_then(|chat| chat.persona.as_ref()).map(light).unwrap_or_default();
        let theme = Theme::new(&character, &you);
        if theme != self.look.theme {
            self.look = Look { theme, revision: self.look.revision + 1 };
        }
    }

    /// Before each drawing: what today is, and how this Mac writes it.
    pub fn note(&self, cx: &Cx<App>) {
        let now = Zoned::now();
        *self.dates.borrow_mut() = Dates::new(&now, cx.locale(), cx.uses_24_hour_time());
        // A message sent today says when, and from midnight on it says yesterday's date.
        if let Ok(midnight) = now.tomorrow().and_then(|day| day.start_of_day()) {
            cx.wake_at_unix(midnight.timestamp().as_millisecond());
        }
    }

    /// Whether something is still being made for the window on another thread.
    pub fn is_busy(&self) -> bool {
        self.backdrop.is_busy() || self.plan.is_busy()
    }

    pub fn unfold(&mut self, message: &Arc<str>) {
        if !self.unfolded.remove(message) {
            self.unfolded.insert(Arc::clone(message));
        }
    }

    fn turns(&self) -> u32 {
        self.turned.as_ref().map_or(0, |(_, turn)| turn.count)
    }

    /// Shows another take of a message.
    pub fn turn(&mut self, message: &Arc<str>, from: usize, to: usize) {
        self.turning = Some((Arc::clone(message), from));
        self.act(Act::Take { message: Arc::clone(message), to });
    }

    pub fn open_chat(&mut self, id: String, _: &mut Tx) {
        self.picking = false;
        self.send(Command::OpenChat(id));
    }

    pub fn copy_library(&self, from: PathBuf, to: PathBuf) {
        self.send(Command::CopyLibrary { from, to });
    }
}
