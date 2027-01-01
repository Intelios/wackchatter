//! What the window knows: the engine's newest snapshot, and what is open, unfolded or picked.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use jiff::Zoned;
use rune::{Cx, Key, KeyEvent, Tx, Waker};
use wackchatter_engine::{Act, Command, Engine, Folders, Pictures, Row, Speaker, Transcript, View};
use wackchatter_story::color::Rgb;
use wackchatter_story::prompt::Kind;

use crate::arena::Arena;
use crate::backdrop::Backdrop;
use crate::characters::Characters;
use crate::chat::{self, Edit, Part, Plan, Turn, Way};
use crate::choice::Choosing;
use crate::cocreator::Cocreator;
use crate::colors::Colors;
use crate::dates::Dates;
use crate::dots::Dots;
use crate::drops::Drops;
use crate::home::{Home, LIME};
use crate::inspect::Inspect;
use crate::island::{Island, Notice};
use crate::line::Line;
use crate::links::Links;
use crate::lorebooks::Lorebooks;
use crate::margin::{Margin, Tool};
use crate::memory::Memory;
use crate::menu::Menus;
use crate::personas::Personas;
use crate::popup::Popup;
use crate::preset::Preset;
use crate::reader::Reader;
use crate::settings::Settings;
use crate::spelling::Spelling;
use crate::studio::Studio;
use crate::theme::Theme;

/// Everything drawn is drawn in one of these.
#[derive(Debug)]
pub struct Look {
    pub theme: Theme,
    /// Different for every look, so what was drawn in another can be told apart.
    pub revision: u64,
}

pub struct App {
    /// Has the window look at what other threads have finished.
    waker: Option<Waker>,
    engine: Option<Engine>,
    /// The ones on cards, and how many there were when the window was last drawn.
    pub pictures: Option<Arc<Pictures>>,
    made: u64,
    /// The number of the view below.
    seen: u64,
    pub view: View,
    pub look: Look,
    pub backdrop: Backdrop,
    /// The chat as a list.
    pub plan: Plan,
    /// How wide its column was when it was last drawn, and the window.
    pub width: Cell<f32>,
    pub window: Cell<f32>,
    /// Where that is on the screen, once it is on one.
    pub frame: Option<rune::WindowPlacement>,
    /// How large everything was drawn, where 1 is as it was designed.
    pub zoomed: Cell<f32>,
    /// The size last asked for, and with which command.
    pub zooms: Option<(u64, f32)>,
    pub dates: RefCell<Dates>,
    /// Somebody asked their Mac to keep things still.
    pub still: Cell<bool>,
    /// The window is behind another app's.
    pub behind: Cell<bool>,
    /// Messages whose reasoning is unfolded.
    pub unfolded: HashSet<Arc<str>>,
    /// Messages being edited, whichever chat they are in.
    pub edits: Vec<Edit>,
    /// Goes up whenever a message becomes another height than it was measured at.
    pub shape: u64,
    /// The message another take was asked for, and the one it showed.
    turning: Option<(Arc<str>, usize)>,
    /// Something was said that isn't in the chat yet.
    pub saying: bool,
    /// The last message that came in some way of its own, and how many did.
    turned: Option<(Arc<str>, Turn)>,
    turns: u32,
    /// The message another press deletes.
    pub armed: Option<Arc<str>>,
    /// What plays where the reply with this number will be.
    pub dots: Option<(u64, Dots)>,
    /// The message somebody jumped to, and since when it is lit.
    lit: Option<(Arc<str>, f64)>,
    /// It is on its way out.
    fades: bool,
    /// What there is while no chat is.
    pub home: Home,
    pub cocreator: Cocreator,
    pub studio: Studio,
    pub arena: Arena,
    pub line: Line,
    pub island: Island,
    /// What stands beside the chat, and what somebody looks at there.
    pub margin: Margin,
    pub inspect: Inspect,
    pub preset: Preset,
    pub characters: Characters,
    pub reader: Reader,
    pub lorebooks: Lorebooks,
    pub memory: Memory,
    pub personas: Personas,
    pub colors: Colors,
    pub settings: Settings,
    /// What is open over the page.
    pub popup: Option<Popup>,
    /// The list somebody is choosing from, which may be over that.
    pub choosing: Option<Choosing>,
    /// What a right click opened, which is over everything.
    pub menu: Menus,
    /// What is wrong in what somebody writes.
    pub spelling: Spelling,
    /// What is held over the window.
    pub drops: Drops,
    pub links: Links,
}

/// What the window is woken for, by a name of its own. A timer without one stays when another is
/// set, and each sets the next: whatever else woke the window would leave it drawing more often,
/// for good.
pub mod timers {
    use rune::WakeKey;

    pub const LIT: WakeKey = WakeKey::new(1);
    pub const DOTS: WakeKey = WakeKey::new(2);
    pub const LIGHT: WakeKey = WakeKey::new(3);
    pub const NOTICE: WakeKey = WakeKey::new(4);
    pub const ISLAND: WakeKey = WakeKey::new(5);
    pub const WINGS: WakeKey = WakeKey::new(6);
    pub const INSPECT: WakeKey = WakeKey::new(7);
    pub const COPIED: WakeKey = WakeKey::new(8);
    pub const MARGIN: WakeKey = WakeKey::new(9);
    pub const WEATHER: WakeKey = WakeKey::new(10);
    pub const ARENA: WakeKey = WakeKey::new(11);
    pub const LEAVES: WakeKey = WakeKey::new(12);
    pub const FIND: WakeKey = WakeKey::new(13);
    pub const SPELLING: WakeKey = WakeKey::new(14);
}

impl App {
    pub fn new() -> Self {
        Self {
            waker: None,
            engine: None,
            pictures: None,
            made: 0,
            seen: 0,
            view: View::default(),
            look: Look { theme: Theme::new(&[], &[]), revision: 0 },
            backdrop: Backdrop::default(),
            plan: Plan::default(),
            width: Cell::new(0.0),
            window: Cell::new(0.0),
            frame: None,
            zoomed: Cell::new(1.0),
            zooms: None,
            dates: RefCell::new(Dates::new(&Zoned::now(), None, true)),
            still: Cell::new(false),
            behind: Cell::new(false),
            unfolded: HashSet::new(),
            edits: Vec::new(),
            shape: 0,
            turning: None,
            saying: false,
            turned: None,
            turns: 0,
            armed: None,
            dots: None,
            lit: None,
            fades: false,
            home: Home::default(),
            cocreator: Cocreator::default(),
            studio: Studio::default(),
            arena: Arena::default(),
            line: Line::default(),
            island: Island::default(),
            margin: Margin::default(),
            inspect: Inspect::default(),
            preset: Preset::default(),
            characters: Characters::default(),
            reader: Reader::default(),
            lorebooks: Lorebooks::default(),
            memory: Memory::default(),
            personas: Personas::default(),
            colors: Colors::default(),
            settings: Settings::default(),
            popup: None,
            choosing: None,
            menu: Menus::default(),
            spelling: Spelling::default(),
            drops: Drops::default(),
            links: Links::default(),
        }
    }

    /// Starts the engine, on a library if there is one.
    pub fn start(&mut self, library: Option<PathBuf>, folders: Folders, wake: Waker) {
        self.backdrop.start(Arc::clone(&wake));
        self.plan.start(Arc::clone(&wake));
        self.spelling.start(Arc::clone(&wake));
        self.waker = Some(Arc::clone(&wake));
        let engine = Engine::start(folders, move || wake());
        if let Some(root) = library {
            engine.send(Command::OpenLibrary(root));
        }
        self.pictures = Some(Arc::clone(engine.pictures()));
        self.engine = Some(engine);
    }

    /// Ends every reply where it is, and waits until everything is written down.
    pub fn stop(&mut self) {
        self.leave_settings();
        self.engine = None;
    }

    /// Has the next poll come now.
    pub fn wake(&self) {
        if let Some(wake) = &self.waker {
            wake();
        }
    }

    pub fn send(&self, command: Command) {
        self.order(command);
    }

    /// Has the engine do something, for whoever has to know when it is done: [`Self::heard`] says so
    /// by the number this returns.
    pub fn order(&self, command: Command) -> u64 {
        self.engine.as_ref().map_or(0, |engine| engine.send(command))
    }

    /// The number of the last command. Before there is an engine it is the one that opens the library,
    /// which is always the first.
    pub fn asked(&self) -> u64 {
        self.engine.as_ref().map_or(1, Engine::asked)
    }

    /// Whether what is on screen is what became of the command with this number.
    pub fn heard(&self, number: u64) -> bool {
        self.view.heard >= number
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
            let (turns, bench, persona) = (self.turns, Arc::clone(&self.view.bench), self.persona_shown());
            let brings = self.arena_brings();
            self.show_at(view, tx.clock());
            self.hand_on_keyboard(tx);
            self.name_new_entry(tx);
            let changes = self.margin.tool == Some(Tool::Preset) && self.view.bench.changes != bench.changes;
            let brings = self.arena_brings() != brings;
            if self.turns != turns || changes || brings || self.persona_shown() != persona {
                // Rune moves nothing on its own for news from another thread. Asked for motion and
                // then for none, it moves what enters even so: the new words, the sign that
                // something in the preset was changed, who you are now, or who wrote what.
                tx.animated();
                tx.instant();
            }
            self.arrive_by_link(tx);
            changed = true;
        }
        self.tend_menu();
        self.wait(tx);
        self.light_line(tx);
        changed |= self.fade(tx);
        changed |= self.follow_spelling(tx);
        changed |= self.move_island(tx);
        changed |= self.follow_find(tx);
        changed |= self.follow_looks(tx);
        changed |= self.follow_inspect(tx);
        changed |= self.follow_change(tx);
        changed |= self.follow_to_studio(tx);
        changed |= self.follow_to_cocreator(tx);
        changed |= self.look_for_pictures();
        self.show_new_folder(tx);
        self.follow_entry(tx);
        self.move_margin(tx);
        changed |= self.move_weather(tx);
        self.move_arena(tx);
        self.follow_round(tx);
        self.backdrop.poll() || changed
    }

    /// Whether there are more of the pictures somebody could see.
    fn look_for_pictures(&mut self) -> bool {
        let made = self.pictures.as_ref().map_or(0, |pictures| pictures.made());
        std::mem::replace(&mut self.made, made) != made
    }

    /// Lights a message up, for as long as it takes to see which one it is.
    pub fn light(&mut self, message: &Arc<str>, tx: &Tx) {
        (self.lit, self.fades) = (Some((Arc::clone(message), tx.clock())), false);
    }

    /// Whether this message is lit, and hasn't begun to fade.
    pub fn is_lit(&self, message: &str) -> Option<bool> {
        self.lit.as_ref().filter(|(lit, _)| **lit == *message).map(|_| !self.fades)
    }

    fn fade(&mut self, tx: &mut Tx) -> bool {
        const LIT: f64 = 2.0;
        let Some((_, since)) = self.lit else { return false };
        let ends = if self.fades { LIT + f64::from(chat::FADES) } else { LIT };
        let left = since + ends - tx.clock();
        if left > 0.0 {
            tx.wake_at_key(timers::LIT, since + ends);
            return false;
        }
        if self.fades {
            self.lit = None;
        } else {
            self.fades = true;
            tx.wake_after_key(timers::LIT, Duration::ZERO);
        }
        true
    }

    /// Keeps the dots going for as long as there is nothing else to see of a reply.
    fn wait(&mut self, tx: &mut Tx) {
        let live = self.view.chat.as_ref().and_then(|chat| chat.live.as_ref());
        let Some(live) = live.filter(|live| live.row.is_some() && live.is_silent()) else {
            self.dots = None;
            return;
        };
        let (_, dots) = match self.dots.take().filter(|(number, _)| *number == live.number) {
            Some(playing) => self.dots.insert(playing),
            None => self.dots.insert((live.number, Dots::new(RandomState::new().build_hasher().finish()))),
        };
        let still = self.still.get();
        dots.step(tx.clock(), chat::dots_width(self.width.get()), &self.look.theme, still);
        if !still && tx.window_visible() {
            tx.wake_after_key(timers::DOTS, Duration::ZERO);
        }
    }

    /// Shows this from now on.
    pub fn show_at(&mut self, view: View, now: f64) {
        let before = std::mem::replace(&mut self.view, view);
        let (was, is) = (before.chat.clone(), self.view.chat.clone());
        if is.as_ref().map(|chat| &chat.chat) != was.as_ref().map(|chat| &chat.chat) {
            self.unfolded.clear();
            (self.turning, self.turned, self.armed, self.saying, self.lit) = (None, None, None, false, None);
            self.leave_find();
            self.popup = self.popup.take().filter(|popup| matches!(popup, Popup::Island(_)));
            self.choosing = None;
            // Studio closes the chat temporarily while somebody edits a card.
            if is.is_none() && !self.studio.here {
                self.characters.forget_place();
            }
            self.home.leave();
        } else if let (Some(is), Some(was)) = (&is, &was) {
            self.arrive(is, was);
        }
        if let (Some(is), Some(was)) = (&is, &was)
            && is.card != was.card
        {
            self.backdrop.switches += 1;
        }
        if before.safe.root != self.view.safe.root {
            // Whatever was open in them is in another library.
            (self.preset, self.characters, self.reader) = Default::default();
            (self.lorebooks, self.memory, self.personas) = Default::default();
            self.home = Home::default();
            self.cocreator = Cocreator::default();
            self.studio = Studio::default();
            self.leave_arena();
            self.arena = Arena::default();
        }
        self.tend_home();
        self.tend_session();
        self.tend_studio(now);
        self.tend_arena(now);
        self.tend_line();
        self.tend_sheet();
        self.tend_island(&before, now);
        self.tend_margin();
        self.tend_inspect();
        self.tend_preset();
        self.tend_characters();
        self.tend_card();
        self.tend_lorebooks();
        self.tend_memory();
        self.tend_personas();
        self.tend_connections();
        self.tend_scripts();
        self.tend_safe();
        self.close_edits();
        self.plan.show(self.view.chat.as_ref());
        self.tend_find();
        self.wear_colors();
    }

    /// Has everything be in the colours of whoever is on screen.
    pub fn wear_colors(&mut self) {
        let light = |speaker: &Arc<Speaker>| -> Vec<Rgb> { speaker.colors.aura.clone() };
        let chat = self.view.chat.as_ref();
        let crafted = self.crafted_person().filter(|_| self.is_crafting()).map(|person| &person.who);
        let host = chat.map(|chat| &chat.character).or(crafted).or_else(|| self.host());
        // The Co-Creators and the Arena are the app's own, whoever is worked on or written there.
        let character =
            if self.is_creating() || self.is_in_arena() { vec![LIME] } else { host.map(light).unwrap_or_default() };
        let you = match chat {
            Some(chat) => chat.persona.as_ref().map(light),
            // Without a chat you are whoever the next one begins with.
            None => self.somebody().map(|you| light(&you.who)),
        };
        let you = you.unwrap_or_default();
        let theme = Theme::new(&character, &you);
        if theme != self.look.theme {
            self.look = Look { theme, revision: self.look.revision + 1 };
        }
    }

    /// The same for scenes and tests, whose clock hasn't moved yet.
    #[cfg(any(debug_assertions, test))]
    pub fn show(&mut self, view: View) {
        self.show_at(view, 0.0);
    }

    /// Works out whether something new in a chat should come in some way of its own. Nearly
    /// everything is simply there.
    fn arrive(&mut self, now: &Transcript, before: &Transcript) {
        let ended = before.live.as_ref().filter(|was| now.live.as_ref().is_none_or(|live| live.number != was.number));
        let begun = now.live.as_ref().filter(|live| before.live.as_ref().is_none_or(|was| was.number != live.number));
        let last = now.rows.last();
        if let Some((message, from)) = &self.turning
            && let Some(row) = now.rows.iter().rfind(|row| row.id == *message)
            && row.swipe != *from
        {
            let (message, way) = (Arc::clone(message), if row.swipe > *from { Way::Next } else { Way::Previous });
            self.turn_to(message, way);
            self.turning = None;
        } else if let Some(row) = begun.and_then(|live| live.row.as_ref().filter(|_| again(live.kind))) {
            // Another try at a reply is a new take of it, even where the old one is given up.
            self.turn_to(Arc::clone(&row.id), Way::Next);
        } else if let Some(was) = ended
            && let (Some(row), Some(arrived)) = (last, &was.row)
            && row.id == arrived.id
        {
            if row.swipe < arrived.swipe {
                // It came to nothing, and the last one is back.
                self.turn_to(Arc::clone(&row.id), Way::Previous);
            } else if was.whole {
                self.turn_to(Arc::clone(&row.id), Way::Whole);
            } else {
                self.turned = None;
            }
        } else if self.saying
            && let Some(said) = last.filter(|row| row.yours && before.rows.last().is_none_or(|last| last.id != row.id))
        {
            self.saying = false;
            self.turn_to(Arc::clone(&said.id), Way::Said);
        }
    }

    fn turn_to(&mut self, message: Arc<str>, way: Way) {
        self.turns += 1;
        // Another take has other thoughts.
        if self.unfolded.remove(&message) {
            self.shape += 1;
        }
        self.turned = Some((message, Turn { count: self.turns, way }));
    }

    /// Before each drawing: what today is, and how this Mac writes it.
    pub fn note(&self, cx: &Cx<App>) {
        let now = Zoned::now();
        *self.dates.borrow_mut() = Dates::new(&now, cx.locale(), cx.uses_24_hour_time());
        // A message sent today says when, and from midnight on it says yesterday's date.
        if let Ok(midnight) = now.tomorrow().and_then(|day| day.start_of_day()) {
            cx.wake_at_unix(midnight.timestamp().as_millisecond());
        }
        self.window.set(cx.window_width());
        self.still.set(cx.is_reduced_motion());
        self.behind.set(!cx.window_focused());
    }

    /// A key that nothing with the keyboard's attention wanted. True if it did something here.
    pub fn key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        match event.key {
            Key::Command('k') => self.turn_search(tx),
            Key::Command('f') => self.find(tx),
            Key::Command('s') => self.save_what_is_open(),
            Key::Command('H') => self.go_home(tx),
            Key::Command('g' | 'G') => self.find_next(!event.mods.shift, tx),
            Key::Command('=' | '+') => self.zoom_by(1, tx),
            Key::Command('-' | '_') => self.zoom_by(-1, tx),
            Key::Command('0') => self.zoom_by(0, tx),
            _ => return self.arena_key(event, tx) || self.session_key(event, tx) || self.home_key(event, tx),
        }
        true
    }

    /// Saves the card or the draft somebody works on.
    pub fn save_what_is_open(&mut self) {
        if self.is_crafting() {
            self.save_card();
        } else {
            self.save_draft();
        }
    }

    /// Whether something is still being made for the window on another thread.
    pub fn is_busy(&self) -> bool {
        self.backdrop.is_busy()
            || self.plan.is_busy()
            || self.pictures.as_ref().is_some_and(|pictures| pictures.is_busy())
    }

    pub fn unfold(&mut self, message: &Arc<str>) {
        if !self.unfolded.remove(message) {
            self.unfolded.insert(Arc::clone(message));
        }
        self.shape += 1;
    }

    /// How a message comes in, if it does in some way of its own.
    pub fn turned(&self, message: &str) -> Option<Turn> {
        self.turned.as_ref().filter(|(turned, _)| **turned == *message).map(|(_, turn)| *turn)
    }

    /// Shows another take of a message.
    pub fn turn(&mut self, message: &Arc<str>, from: usize, to: usize) {
        self.turning = Some((Arc::clone(message), from));
        self.act(Act::Take { message: Arc::clone(message), to });
    }

    /// Has something written, with nothing said about how.
    pub fn write(&mut self, kind: Kind) {
        self.act(Act::Write { kind, steer: String::new() });
    }

    pub fn copy(&mut self, words: &str, tx: &mut Tx) {
        tx.copy(words);
        self.tell(Notice::copied(), tx.clock());
    }

    /// The message with this id, and where in the chat it is.
    pub fn row(&self, message: &str) -> Option<(usize, &Arc<Row>)> {
        self.view.chat.as_ref()?.rows.iter().enumerate().rfind(|(_, row)| *row.id == *message)
    }

    pub fn edit(&mut self, message: &Arc<str>, part: Part, tx: &mut Tx) {
        let field = chat::field_of(message, part);
        if !self.edits.iter().any(|edit| edit.is_of(message, part))
            && let (Some(chat), Some((_, said))) = (&self.view.chat, self.row(message))
            && let Some(edit) = Edit::new(&chat.chat, said, part)
        {
            self.edits.push(edit);
            // It opens where the words are, without coming in from anywhere.
            self.turned = None;
            self.shape += 1;
        }
        tx.focus_when_shown(field, false);
    }

    pub fn finish_edit(&mut self, message: &Arc<str>, part: Part, save: bool, tx: &mut Tx) {
        tx.blur();
        let Some(at) = self.edits.iter().position(|edit| edit.is_of(message, part)) else { return };
        let edit = &mut self.edits[at];
        if save && *edit.text.text != *edit.was {
            // It stays until the chat has the new words, or the old ones would be there for a moment.
            edit.sent = true;
            let (message, text) = (Arc::clone(message), edit.text.text.clone());
            self.act(match part {
                Part::Words => Act::Edit { message, text },
                Part::Thoughts => Act::Rethink { message, text },
            });
            return;
        }
        self.edits.remove(at);
        self.shape += 1;
    }

    /// Closes the editors whose words are in the chat by now, and those of a message or a take that
    /// isn't.
    fn close_edits(&mut self) {
        let Some(chat) = &self.view.chat else { return };
        let count = self.edits.len();
        self.edits.retain(|edit| edit.stands(chat));
        if self.edits.len() != count {
            self.shape += 1;
        }
    }

    pub fn open_chat(&mut self, id: String, _: &mut Tx) {
        self.popup = None;
        self.send(Command::OpenChat(id));
    }

    pub fn copy_library(&self, from: PathBuf, to: PathBuf) {
        self.send(Command::CopyLibrary { from, to });
    }
}

/// Whether this is another try at something that was there.
fn again(kind: Kind) -> bool {
    matches!(kind, Kind::Swipe | Kind::Regenerate)
}
