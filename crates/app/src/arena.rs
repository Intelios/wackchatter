//! The Arena: which model writes somebody's characters best.
//!
//! It opens on the leaderboard ([`board`], and under it the [`numbers`]). The Benchmark ([`room`])
//! compares replies, blind or with their names showing, [`cups`] are tournaments, and [`setup`] says
//! what rounds are drawn from. The models that play are on the island. Who wrote what isn't known here
//! before somebody has picked: the engine only says it then.

mod board;
mod cups;
mod duel;
mod numbers;
mod people;
mod room;
mod setup;

use std::sync::Arc;
use std::time::Duration;

use rune::text::{RichLayoutOptions, measure_styled};
use rune::{
    Color, Cursor, Cx, El, Icon, Key, KeyEvent, TextEdit, TextStyle, Tx, col, el, oklcha, row, text, text_input,
};
use wackchatter_engine::arena::{Arena as Shown, Ring};
use wackchatter_engine::{Command, Library, Play};
use wackchatter_story::arena::{Mark, Verdict};

use crate::app::App;
use crate::choice::{Choices, opens};
use crate::controls::QUICK;
use crate::icons::{self, icon};
use crate::margin::glides;
use crate::theme::{Theme, body, mono};

pub use self::people::over;
#[cfg(any(debug_assertions, test))]
pub use self::setup::cuts;

/// Everything over the page: the island, and the tabs beside it.
const ABOVE: f32 = 74.0;
/// How tall the way back and a tab are.
const WAY: f32 = 36.0;
/// From how much room on the way back says where it leads, and from how much on the tabs stand side by side.
const WORDS: f32 = 1_228.0;
const TABS: f32 = 940.0;

/// The parts of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Screen {
    #[default]
    Board,
    Bench,
    Cups,
    Setup,
}

impl Screen {
    pub const ALL: [Self; 4] = [Self::Board, Self::Bench, Self::Cups, Self::Setup];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Board => "Leaderboard",
            Self::Bench => "Benchmark",
            Self::Cups => "Tournaments",
            Self::Setup => "Setup",
        }
    }
}

/// What another press does for good.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Armed {
    /// Takes a model out of the pool.
    Leave(Arc<str>),
    /// Erases every round of one that isn't in it any more.
    Erase(Arc<str>),
    /// Erases all rounds.
    Clear,
    Cue(Arc<str>),
    Cup(Arc<str>),
}

/// What somebody has open here, and what they type.
#[derive(Default)]
pub struct Arena {
    here: bool,
    /// The last thing the engine was told on the way here. Until then there may still be a chat.
    came: u64,
    /// The chat somebody came from.
    from: Option<String>,
    /// The last thing that was changed here.
    sent: u64,
    screen: Screen,
    armed: Option<Armed>,
    /// Somebody has seen what the sitting did.
    hides_sitting: bool,
    /// The lines that stand out among the ratings, once somebody has picked any.
    lit: Option<Vec<Arc<str>>>,
    /// The round that was opened last, to go to where it is shown.
    opened: Option<Arc<str>>,
    room: room::State,
    cups: cups::State,
    setup: setup::State,
    /// What is typed to find a character.
    seek: TextEdit,
}

impl App {
    /// Whether the Arena is what is on screen.
    pub fn is_in_arena(&self) -> bool {
        matches!(self.view.library, Library::Open(_)) && self.view.chat.is_none() && self.arena.here
    }

    /// Whether somebody is on their way there, or there already.
    pub fn is_for_arena(&self) -> bool {
        self.arena.here
    }

    pub fn come_to_arena(&mut self, tx: &mut Tx) {
        if !matches!(self.view.library, Library::Open(_)) {
            return;
        }
        let chat = self.view.chat.as_ref().map(|chat| chat.chat.to_string());
        self.leave_cocreator();
        self.leave_studio();
        self.fold_island(tx);
        if self.margin.tool.is_some() {
            self.open_tool(None, tx);
        }
        if !self.arena.here {
            self.arena = Arena { here: true, ..Arena::default() };
            self.arena.came = self.order(Command::Arena(Play::Look(true)));
        }
        if chat.is_some() {
            self.arena.from = chat;
            self.arena.came = self.order(Command::CloseChat);
        }
        self.wear_colors();
    }

    /// Goes away from here, wherever that is. What is being written goes on.
    pub fn leave_arena(&mut self) {
        if std::mem::take(&mut self.arena.here) {
            self.send(Command::Arena(Play::Look(false)));
        }
    }

    /// Goes wherever somebody came from.
    fn leave_arena_for_chat(&mut self, tx: &mut Tx) {
        let from = self.arena_came_from();
        self.go_home(tx);
        if let Some(chat) = from {
            self.open_chat(chat, tx);
        }
    }

    /// The chat somebody left for this, while there is one.
    fn arena_came_from(&self) -> Option<String> {
        let from = self.arena.from.as_ref()?;
        self.view.chats.iter().any(|line| line.chat.id == *from).then(|| from.clone())
    }

    /// Does something here.
    pub fn play(&mut self, what: Play) {
        self.arena.sent = self.order(Command::Arena(what));
    }

    pub fn show_arena(&mut self, screen: Screen) {
        self.leave_arena_screen();
        self.arena.screen = screen;
    }

    /// Whatever only counts once somebody leaves it does now.
    fn leave_arena_screen(&mut self) {
        self.arena.armed = None;
        self.leave_cup_name();
    }

    /// Goes back on what another press would do.
    pub fn disarm_arena(&mut self) {
        self.arena.armed = None;
    }

    /// Whether another press means it. The first one only asks.
    pub fn sure_in_arena(&mut self, what: Armed) -> bool {
        let sure = self.arena.armed.as_ref() == Some(&what);
        self.arena.armed = (!sure).then_some(what);
        sure
    }

    pub fn is_armed_arena(&self, what: &Armed) -> bool {
        self.arena.armed.as_ref() == Some(what)
    }

    /// Takes in what became of it.
    pub fn tend_arena(&mut self, now: f64) {
        if self.view.chat.is_some() && self.arena.here && self.heard(self.arena.came) {
            // Somebody went to a chat from here.
            self.leave_arena();
        }
        let Some(shown) = self.view.arena.clone().filter(|_| self.arena.here) else { return };
        self.tend_room(&shown, now);
        self.tend_cups(&shown);
        self.lay_setup(&shown);
        if self.heard(self.arena.sent) {
            self.arena.setup.follow(&shown.settings);
        }
    }

    /// A key that nothing with the keyboard's attention wanted.
    pub fn arena_key(&mut self, event: &KeyEvent, _: &mut Tx) -> bool {
        if !self.is_in_arena() || self.popup.is_some() || self.choosing.is_some() {
            return false;
        }
        let Some(shown) = self.view.arena.clone() else { return false };
        let ring = match self.arena.screen {
            Screen::Bench if !self.arena.room.labelled => Ring::Blind,
            Screen::Bench => Ring::Bench,
            Screen::Cups if self.arena.cups.fight(&shown).is_some() => Ring::Cup,
            _ => return false,
        };
        let letter = match &event.key {
            Key::Text(letter) => letter.as_str(),
            _ => "",
        };
        if event.key == Key::Escape {
            if shown.busy {
                self.play(Play::Stop);
            }
            return shown.busy;
        }
        if ring == Ring::Bench {
            return false;
        }
        let verdict = match letter {
            "1" => Some(Verdict::Left),
            "2" => Some(Verdict::Right),
            "3" | "=" => Some(Verdict::Tie),
            "4" | "0" => Some(Verdict::Bad),
            _ => None,
        };
        if let Some(verdict) = verdict {
            self.vote(ring, verdict);
            return true;
        }
        let goes_on = event.key == Key::Enter || letter == " ";
        goes_on && self.go_on(ring, &shown)
    }

    /// Says which reply somebody would keep, where that can be said.
    fn vote(&mut self, ring: Ring, verdict: Verdict) {
        let Some(shown) = &self.view.arena else { return };
        let (bout, decided, again) = match ring {
            Ring::Blind => (shown.blind.bout.as_ref(), shown.blind.verdict.is_some(), false),
            Ring::Bench => return,
            Ring::Cup => {
                let Some(fight) = &shown.cups.fight else { return };
                (Some(&fight.bout), fight.verdict.is_some(), fight.again)
            }
        };
        let decides = matches!(verdict, Verdict::Left | Verdict::Right) || !again;
        if !decided && decides && bout.is_some_and(|bout| bout.can_be_judged()) {
            self.play(Play::Vote(ring, verdict));
        }
    }

    /// What Return does: the next round, or the way back to the bracket.
    fn go_on(&mut self, ring: Ring, shown: &Shown) -> bool {
        match ring {
            Ring::Blind if room::goes_on(shown) => self.play(Play::Round),
            Ring::Cup if shown.cups.fight.as_ref().is_some_and(|fight| fight.verdict.is_some()) => {
                self.play(Play::Back);
            }
            _ => return false,
        }
        true
    }

    /// Shows the ratings as they are once they have counted up.
    #[cfg(any(debug_assertions, test))]
    pub fn finish_counting(&mut self) {
        self.arena.room.counting.finish();
    }

    /// Whether everything that was done here is on screen.
    #[cfg(test)]
    pub fn follows_arena(&self) -> bool {
        self.heard(self.arena.sent) && self.heard(self.arena.came)
    }
}

pub fn view(app: &App, cx: &Cx<App>) -> El {
    let Some(shown) = &app.view.arena else { return el() };
    let page = match app.arena.screen {
        Screen::Board => board::view(app, shown),
        Screen::Bench => room::view(app, shown),
        Screen::Cups => cups::view(app, shown, cx),
        Screen::Setup => setup::view(app, shown),
    };
    let page = page.key(app.arena.screen.name()).transition(rune::Transition::none());
    glides(col().w_full().h_full().pt(ABOVE).child(page), &app.margin.home)
}

/// How the way back and the tabs stand, for how much room there is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ways {
    Whole,
    Close,
    /// One that opens a list of them.
    One,
}

impl Ways {
    fn of(app: &App) -> Self {
        match app.margin.room(app.window.get()).1 {
            WORDS.. => Self::Whole,
            TABS.. => Self::Close,
            _ => Self::One,
        }
    }

    /// The letters of a tab, and the room at its ends.
    const fn tab(self) -> (TextStyle, f32) {
        match self {
            Self::Whole => (body(13.5, 400.0), 14.0),
            _ => (body(13.0, 400.0), 9.0),
        }
    }
}

fn back_to(app: &App) -> &'static str {
    if app.arena_came_from().is_some() { "Back to chat" } else { "Home" }
}

/// How wide some words are.
fn wide(label: &str, font: TextStyle) -> f32 {
    measure_styled(label, &[], &[], font, None, RichLayoutOptions::new()).0
}

/// How far the ways reach into the page, from where they begin.
pub fn ways_out(app: &App) -> f32 {
    let ways = Ways::of(app);
    let (font, pad) = ways.tab();
    let tabs = Screen::ALL.iter().map(|screen| wide(screen.name(), font) + 2.0 * pad + 2.0);
    match ways {
        Ways::Whole => 50.0 + wide(back_to(app), body(13.5, 400.0)) + tabs.sum::<f32>(),
        Ways::Close => WAY + 2.0 + tabs.sum::<f32>(),
        Ways::One => WAY + 2.0 + 126.0,
    }
}

/// The way back and the parts of it, at the top of the window. They come before the island in the tree, as
/// the Studio's do.
pub fn ways(app: &App) -> Option<El> {
    if !app.is_in_arena() {
        return None;
    }
    let theme = &app.look.theme;
    let ways = Ways::of(app);
    let label = back_to(app);
    let back = row()
        .key("way back")
        .h(WAY)
        .items_center()
        .gap(7.0)
        .radius(WAY / 2.0)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label_static(label)
        .on_press(App::leave_arena_for_chat)
        .child(icon(&icons::CHEVRON_LEFT, icons::SMALL, theme.muted).group_color(theme.text));
    let back = if ways == Ways::Whole {
        let label = text(label).font(body(13.5, 400.0)).color(theme.muted).group_color(theme.text).nowrap();
        back.pl(10.0).pr(14.0).mr(4.0).child(label)
    } else {
        back.w(WAY).justify_center().help(label)
    };
    let here = app.arena.screen;
    let (font, pad) = ways.tab();
    let tab = |screen: Screen| {
        let ink = if screen == here { theme.text } else { theme.muted };
        let tab = row()
            .key(screen.name())
            .h(WAY)
            .items_center()
            .px(pad)
            .radius(WAY / 2.0)
            .hover_group()
            .cursor(Cursor::Pointer)
            .role("tab")
            .checked(screen == here)
            .label_static(screen.name())
            .on_press(move |app: &mut App, _: &mut Tx| app.show_arena(screen))
            .child(text(screen.name()).font(font).color(ink).group_color(theme.text).nowrap());
        if screen == here { tab.fill(theme.raised).border(1.0, theme.line) } else { tab }
    };
    let whole = row()
        .items_center()
        .gap(2.0)
        .pin(Some(app.stand().ends()[0]), Some((ABOVE - WAY) / 2.0), None, None)
        .paint_order(1)
        .child(back);
    Some(if ways == Ways::One {
        let shown = row()
            .h(WAY)
            .items_center()
            .gap(6.0)
            .pl(14.0)
            .pr(10.0)
            .radius(WAY / 2.0)
            .fill(theme.raised)
            .border(1.0, theme.line)
            .child(text(here.name()).font(font).color(theme.text).nowrap())
            .child(icon(&icons::CHEVRON_DOWN, icons::SMALL, theme.faint));
        whole.child(opens(shown, "parts of the arena", "Part of the Arena", here.name(), app, |app| {
            let at = Screen::ALL.iter().position(|screen| *screen == app.arena.screen);
            Choices::new(Screen::ALL.map(Screen::name), at, |app, n, _| app.show_arena(Screen::ALL[n]))
        }))
    } else {
        whole.child(row().gap(2.0).role("tablist").label_static("Arena").children(Screen::ALL.map(tab)))
    })
}

/// The colour a model has wherever it turns up.
pub fn series(number: usize) -> Color {
    const EACH: [u32; 8] =
        [0xc2_ee_4a, 0x51_a0_de, 0xe1_8a_24, 0xa7_8b_fa, 0x2d_d4_bf, 0xff_8f_a3, 0xf7_c9_48, 0x46_a7_58];
    Color::srgb(EACH[number % EACH.len()])
}

/// What went up, what went down, and what did neither.
pub fn up() -> Color {
    oklcha(0.82, 0.16, 140.0, 1.0)
}

fn less_up() -> Color {
    oklcha(0.72, 0.12, 140.0, 1.0)
}

pub fn down() -> Color {
    oklcha(0.72, 0.15, 28.0, 1.0)
}

fn even() -> Color {
    oklcha(0.8, 0.1, 85.0, 1.0)
}

fn neither() -> Color {
    oklcha(0.6, 0.02, 125.0, 1.0)
}

/// What is written on any of those.
fn on_color() -> Color {
    oklcha(0.15, 0.02, 125.0, 1.0)
}

/// How a round went, in a strip of them.
pub fn verdict_color(verdict: Verdict, theme: &Theme) -> Color {
    match verdict {
        Verdict::Left | Verdict::Right => theme.accent,
        Verdict::Tie => even(),
        Verdict::Bad => neither(),
    }
}

fn mark_color(mark: Mark) -> Color {
    match mark {
        Mark::Won => up(),
        Mark::Lost => down().alpha(0.8),
        Mark::Tie => even(),
        Mark::Bad => neither(),
    }
}

/// The dot of a model's colour.
pub fn dot(number: usize) -> El {
    el().size(8.0, 8.0).radius(4.0).fill(series(number))
}

/// How long a reply took.
fn seconds(took: Duration) -> String {
    let long = took.as_secs_f64();
    if long < 10.0 { format!("{long:.1} s") } else { format!("{} s", long.round()) }
}

/// How long a sitting was.
fn span(milliseconds: i64) -> String {
    let minutes = ((milliseconds as f64 / 60_000.0).round() as i64).max(1);
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

/// So many tokens, without the last three digits.
fn thousands(tokens: u64) -> String {
    if tokens < 1_000 { tokens.to_string() } else { format!("{}k", (tokens as f64 / 1_000.0).round()) }
}

/// What something cost.
pub fn dollars(amount: f64) -> String {
    match amount {
        0.0 => "$0".into(),
        ..0.01 => format!("${amount:.3}"),
        _ => format!("${amount:.2}"),
    }
}

/// A field of one line, in a box this tall.
fn one_line(edit: &TextEdit, key: impl Into<String>, size: f32, tall: f32, theme: &Theme) -> El {
    let font = body(size, 400.0);
    text_input(edit, font)
        .key(key.into())
        .single_line()
        .h(tall)
        .px(if tall < 40.0 { 12.0 } else { 14.0 })
        .py((tall - font.line_height) / 2.0)
        .radius(if tall < 40.0 { 10.0 } else { 12.0 })
        .fill(theme.raised)
        .color(theme.text)
        .caret(theme.text, theme.selection)
        .focus_ring(1.0, -1.0, theme.accent_line)
        .focus_ring_always()
}

/// A number, or something about one.
pub fn figure(words: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(words.into()).font(TextStyle { weight, ..mono(size) }).color(color).nowrap()
}

/// Small letters that name what is under them.
pub fn caps(words: &str, theme: &Theme) -> El {
    let style = TextStyle { tracking: 0.88, ..body(11.0, 500.0) };
    text(words.to_uppercase()).font(style).color(theme.faint).nowrap()
}

/// How many of something there are, in words.
fn many(count: usize, one: &str) -> String {
    crate::island::count(count, one)
}

impl App {
    /// What a card is called, also when it isn't in the library any more.
    fn card_name(&self, card: &str) -> String {
        match self.person(card) {
            Some(person) => person.who.name.clone(),
            None => card.strip_suffix(".png").unwrap_or(card).to_owned(),
        }
    }
}

/// Somebody's face, or the letter they begin with.
fn face_of(app: &App, card: &str, across: f32) -> El {
    let person = app.person(card);
    let portrait = person.and_then(|person| person.who.portrait.as_deref());
    let size = crate::faces::Size { across, letter: across * 0.42 };
    crate::faces::face(&app.look.theme, portrait, &app.card_name(card), false, size)
}

/// The same as in a chat: a ghost of a button with a sign in front.
fn ghost(sign: Option<&'static Icon>, label: impl Into<String>, theme: &Theme) -> El {
    let label = label.into();
    row()
        .h(38.0)
        .items_center()
        .gap(7.0)
        .px(15.0)
        .radius(19.0)
        .border(1.0, theme.line_strong)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label(label.clone())
        .children(sign.map(|sign| icon(sign, icons::SMALL, theme.soft).group_color(theme.text)))
        .child(text(label).font(body(13.5, 400.0)).color(theme.soft).group_color(theme.text).nowrap())
}

/// The one that does what the page is for.
fn pill(sign: Option<&'static Icon>, label: impl Into<String>, tall: f32, theme: &Theme) -> El {
    let label = label.into();
    let (size, pad) = match tall {
        40.0.. => (15.0, 22.0),
        36.0.. => (13.5, 16.0),
        _ => (12.5, 14.0),
    };
    row()
        .h(tall)
        .items_center()
        .gap(7.0)
        .px(pad)
        .radius(tall / 2.0)
        .fill(theme.accent)
        .hover_brightness(1.06)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label(label.clone())
        .children(sign.map(|sign| icon(sign, icons::SMALL, theme.accent_ink)))
        .child(text(label).font(body(size, 650.0)).color(theme.accent_ink).nowrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_said_as_in_3_x() {
        let long = |ms| seconds(Duration::from_millis(ms));
        assert_eq!([long(3_240), long(9_940), long(12_600)], ["3.2 s", "9.9 s", "13 s"]);
        assert_eq!([span(10_000), span(2_280_000), span(4_320_000)], ["1 min", "38 min", "1 h 12 min"]);
        assert_eq!([thousands(999), thousands(12_400)], ["999", "12k"]);
        assert_eq!([dollars(0.0), dollars(0.0042), dollars(0.418)], ["$0", "$0.004", "$0.42"]);
    }
}
