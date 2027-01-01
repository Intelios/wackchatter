//! The composer, which 3.x calls the Line: no box, only what you write, standing on a light in your
//! colour. What isn't a message is a command, and everything else that can be asked of a model is a
//! button beside it.

mod light;
mod offers;
mod sheets;

use std::cell::Cell;
use std::collections::HashMap;
use std::f32::consts::FRAC_PI_4;
use std::sync::Arc;

use rune::{
    Align, Anim, Color, Cursor, Curve, Cx, Easing, El, Icon, KeyEvent, Live as Bound, ScrollSpec, Shape, Side,
    TextEdit, TextStyle, Tx, col, el, icon as sign, oklcha, row, text, text_input,
};
use wackchatter_engine::{Act, Row, Transcript};
use wackchatter_library::Job;
use wackchatter_story::commands::{self, Command, whom};
use wackchatter_story::js;
use wackchatter_story::prompt::Kind;
use wackchatter_story::snippets::{Edit, Snippet};

use self::light::{Cue, Light, Reply};
pub use self::offers::Offers;
use self::sheets::Sheet;
use crate::app::{App, timers};
use crate::chat::{Voice, inked, name as name_of};
use crate::colors::light;
use crate::controls::{QUICK, words};
use crate::icons::{self, icon};
use crate::margin::{BESIDE, Tool, column};
use crate::popup::{self, Popup};
use crate::spelling::spelled;
use crate::theme::{GLIDE, Theme, body};

/// Room above the composer and below.
const ABOVE: f32 = 6.0;
const BELOW: f32 = 28.0;
/// The widest it gets.
pub const WIDEST: f32 = 800.0;
/// The most of the window's height that what is written takes before it scrolls.
const TALLEST: f32 = 0.4;
const WRITING: TextStyle = TextStyle { line_height: 26.35, ..TextStyle::new(17.0, 400.0) };
/// Between the buttons, what is written and the light.
const GAP: f32 = 10.0;
const UNDER: f32 = 12.0;
const ACT: f32 = 36.0;
const ACT_GAP: f32 = 2.0;
const ROUND: f32 = 40.0;
/// The least room for what is written that the buttons may leave. With less, all of them are one.
const ROOMY: f32 = 300.0;

/// The keys of what opens popups, and of the field with what is written.
const COMMANDS: &str = "quick commands";
const GUIDES: &str = "guides";
const PLACE: &str = "line";

const BUSY: &str = "Wait for the current reply to finish.";
pub const REMEMBERS: &str = "Wait for the memory to finish.";

/// What is being written in one chat.
#[derive(Debug, Default)]
struct Draft {
    text: TextEdit,
    /// The last thing a model wrote for it that was put in here.
    taken: u64,
}

#[derive(Default)]
pub struct Line {
    /// The chat it is under.
    chat: Option<Arc<str>>,
    draft: Draft,
    /// What was left in the other chats.
    left: HashMap<Arc<str>, Draft>,
    /// Your next message while a model writes it.
    coming: Option<TextEdit>,
    /// Why what was typed went nowhere.
    trouble: Option<String>,
    /// The trouble of the chat itself that the light has flickered for.
    flickered: Option<Arc<str>>,
    offers: Offers,
    /// What is being changed in what opens over it.
    sheet: Sheet,
    focused: bool,
    /// Something was asked for from here, and the caret comes back when the reply is there.
    returns: bool,
    light: Light,
    round: Round,
    /// How wide it was drawn, and where the caret was in it.
    width: Cell<f32>,
    caret: Cell<Option<f32>>,
}

/// The two signs of the round button, which turn into each other, and what is behind them.
struct Round {
    signs: [Sign; 2],
    fill: Bound<Color>,
}

struct Sign {
    seen: Bound<f32>,
    size: Bound<f32>,
    turn: Bound<f32>,
    /// How far it is turned while the other shows.
    away: f32,
}

impl Default for Round {
    fn default() -> Self {
        let sign = |seen: bool, away: f32| Sign {
            seen: Bound::new(f32::from(u8::from(seen))),
            size: Bound::new(if seen { 1.0 } else { SMALL }),
            turn: Bound::new(if seen { 0.0 } else { away }),
            away,
        };
        Self { signs: [sign(true, FRAC_PI_4), sign(false, -FRAC_PI_4)], fill: Bound::new(Color::TRANSPARENT) }
    }
}

/// How small a sign is while the other shows.
const SMALL: f32 = 0.4;

impl Round {
    /// Shows that it sends, or that it stops.
    fn show(&self, stops: bool, theme: &Theme) {
        for (sign, shows) in self.signs.iter().zip([!stops, stops]) {
            sign.seen.set(f32::from(u8::from(shows)));
            sign.size.set(if shows { 1.0 } else { SMALL });
            sign.turn.set(if shows { 0.0 } else { sign.away });
        }
        let fill = if stops { theme.text } else { theme.me };
        // It has no colour yet to come from.
        if self.fill.get() == Color::TRANSPARENT {
            self.fill.snap(fill)
        } else {
            self.fill.set(fill)
        };
    }
}

impl Line {
    /// Goes to another chat, and leaves what is written where it is.
    fn turn_to(&mut self, chat: &Transcript) {
        let mut draft = self.left.remove(&chat.chat).unwrap_or_default();
        if let Some(before) = self.chat.replace(Arc::clone(&chat.chat)) {
            std::mem::swap(&mut draft, &mut self.draft);
            self.left.insert(before, draft);
        } else {
            self.draft = draft;
        }
        // Everything else is about the moment.
        *self = Self {
            chat: self.chat.take(),
            draft: std::mem::take(&mut self.draft),
            left: std::mem::take(&mut self.left),
            flickered: chat.trouble.clone(),
            width: self.width.clone(),
            ..Self::default()
        };
    }

    /// What is in the field: what is written, or what a model is writing for you.
    fn field(&self) -> &TextEdit {
        self.coming.as_ref().unwrap_or(&self.draft.text)
    }

    fn field_mut(&mut self) -> &mut TextEdit {
        self.coming.as_mut().unwrap_or(&mut self.draft.text)
    }

    /// Puts something in place of what is written.
    fn replace(&mut self, text: &str) {
        self.draft.text.set_selection(0, self.draft.text.text.len());
        self.draft.text.insert(text);
        self.offers.replaced();
    }

    fn words(&self) -> &str {
        js::trim(&self.draft.text.text)
    }

    /// As it is for somebody who has got this far.
    #[cfg(any(debug_assertions, test))]
    pub fn begin(&mut self, text: &str) {
        self.draft.text = TextEdit::new(text);
        self.draft.text.set_caret(text.len());
        self.draft.text.focused = true;
        self.focused = true;
    }

    pub fn refuse(&mut self, why: &str) {
        self.trouble = Some(why.to_owned());
    }
}

#[cfg(test)]
impl Line {
    pub fn shown(&self) -> &str {
        &self.field().text
    }

    pub fn trouble(&self) -> Option<&str> {
        self.trouble.as_deref()
    }
}

/// How much of a line this wide is for what is written, and whether the buttons beside it are one.
fn share(width: f32) -> (f32, bool) {
    let beside = 2.0 * (3.0 * ACT + 2.0 * ACT_GAP) + 3.0 * GAP + ROUND;
    let folded = width - beside < ROOMY;
    (width - if folded { ACT + 2.0 * GAP + ROUND } else { beside }, folded)
}

/// What the field of a chat is called.
pub fn field(chat: &str) -> String {
    format!("write {chat}")
}

impl App {
    /// Takes in what became of the chat on screen.
    pub fn tend_line(&mut self) {
        let Some(chat) = &self.view.chat else { return };
        let line = &mut self.line;
        if line.chat.as_ref() != Some(&chat.chat) {
            line.turn_to(chat);
        }
        let coming = chat.live.as_ref().and_then(|live| live.draft.as_ref()).filter(|draft| !draft.is_empty());
        line.coming = coming.map(|draft| {
            let mut edit = TextEdit::new(draft.to_string());
            edit.set_caret(draft.len());
            edit
        });
        if let Some(drafted) = chat.drafted.as_ref().filter(|drafted| drafted.number != line.draft.taken) {
            line.draft.taken = drafted.number;
            line.replace(&drafted.text);
            line.returns = true;
        }
    }

    /// Moves the light on, and brings the caret back once a reply is there.
    pub fn light_line(&mut self, tx: &mut Tx) {
        let Some(chat) = &self.view.chat else { return };
        let (line, now) = (&mut self.line, tx.clock());
        if line.flickered != chat.trouble {
            if chat.trouble.is_some() {
                line.light.alarm(now);
            }
            line.flickered.clone_from(&chat.trouble);
        }
        let reply = chat.live.as_ref().map(|live| Reply {
            theirs: live.kind != Kind::Impersonate,
            stage: live.stage,
            length: live.text().len(),
        });
        line.round.show(reply.is_some(), &self.look.theme);
        let cue = Cue {
            active: line.focused || !line.words().is_empty(),
            blocked: chat.blocked.is_some(),
            reply,
            caret: line.caret.get().filter(|_| line.focused),
            away: self.behind.get(),
        };
        let next = line.light.step(now, &cue, line.width.get(), &self.look.theme, self.still.get());
        if let Some(wait) = next.filter(|_| tx.window_visible()) {
            tx.wake_after_key(timers::LIGHT, wait);
        }
        if reply.is_none() && std::mem::take(&mut line.returns) {
            // Somebody who went on to something else meanwhile stays there.
            let elsewhere = tx.focused().is_some() && !tx.focus_within(PLACE);
            if !elsewhere && self.popup.is_none() {
                tx.focus_when_shown(field(&chat.chat), false);
            }
        }
    }

    /// Why nothing can be asked of a model now.
    fn held(&self) -> Option<&str> {
        let chat = self.view.chat.as_ref()?;
        let busy = chat.live.is_some().then_some(BUSY).or(chat.remembering.is_some().then_some(REMEMBERS));
        chat.blocked.as_deref().or(busy)
    }

    /// Sends what is written, or does it if it is a command.
    fn submit(&mut self, tx: &mut Tx) {
        let words = self.line.words().to_owned();
        if words.is_empty() || self.held().is_some() {
            return;
        }
        let done = match commands::read(&words) {
            None => {
                self.line.light.launch(tx.clock());
                self.saying = true;
                self.to_the_end(tx);
                self.act(Act::Say(words));
                Ok(())
            }
            Some(command) => command.and_then(|command| self.carry_out(command, tx)),
        };
        match done {
            Ok(()) => {
                self.line.draft.text.clear();
                (self.line.trouble, self.line.returns) = (None, true);
            }
            Err(why) => {
                self.line.refuse(&why);
                // It is written where the commands are explained.
                self.line.offers.shut();
                self.line.light.alarm(tx.clock());
            }
        }
    }

    fn carry_out(&mut self, command: Command, tx: &mut Tx) -> Result<(), String> {
        let Some(chat) = self.view.chat.clone() else { return Ok(()) };
        let last = chat.rows.len().checked_sub(1);
        match command {
            Command::Hide(range) | Command::Unhide(range) => {
                let last = last.ok_or("This chat has no messages yet.")?;
                let (from, to) = range.unwrap_or((last, last));
                let hidden = matches!(command, Command::Hide(_));
                self.act(Act::Hide { from: from.min(last), to: to.min(last), hidden });
            }
            Command::Jump(to) => {
                let last = last.ok_or("This chat has no messages to jump to.")?;
                self.jump(&chat, &chat.rows[to.min(last)], tx);
            }
            Command::Rename(title) => self.act(Act::Rename(title)),
            Command::Reload => self.act(Act::Reload),
            Command::Card(_) if !self.has(Tool::Card) => {
                return Err("This character's card isn't there any more.".into());
            }
            Command::Card(words) => self.read_card(Some(&words), tx),
            Command::Persona(who) if who.is_empty() => self.open_tool(Some(Tool::Personas), tx),
            Command::Persona(who) => self.act(Act::PlayAs(self.whom(&who)?)),
            Command::Roll(formula) => {
                self.to_the_end(tx);
                self.act(Act::Roll(formula));
            }
            Command::Impersonate(steer) => self.act(Act::Write { kind: Kind::Impersonate, steer }),
        }
        Ok(())
    }

    /// The persona somebody asked for by name, or nobody. A wrong guess would be written down with
    /// every message from then on, so there is none.
    fn whom(&self, who: &str) -> Result<Option<String>, String> {
        if who.eq_ignore_ascii_case("none") {
            return Ok(None);
        }
        let personas = &self.view.desk.personas;
        let names: Vec<_> =
            personas.iter().map(|one| (one.who.name.as_str(), one.label.as_deref().unwrap_or_default())).collect();
        whom(who, &names).map(|at| Some(personas[at].id.to_string())).map_err(|several| {
            if personas.is_empty() {
                return "There are no personas yet. Create one from Personas.".into();
            }
            if several.is_empty() {
                return format!("No persona matches \"{who}\".");
            }
            let called = several.iter().map(|at| match names[*at] {
                (name, "") => format!("\"{name}\""),
                (name, label) => format!("\"{name} ({label})\""),
            });
            let called: Vec<_> = called.collect();
            format!(
                "\"{who}\" matches {} personas — {}. Pick one from the persona switcher.",
                several.len(),
                called.join(", ")
            )
        })
    }

    /// Shows the end of the chat, and stays there.
    fn to_the_end(&self, tx: &mut Tx) {
        if let Some(chat) = &self.view.chat {
            tx.scroll_to_bottom_instant(name_of(chat));
        }
    }

    /// Shows a message in the middle of the window, lit for a moment.
    fn jump(&mut self, chat: &Transcript, said: &Row, tx: &mut Tx) {
        let transcript = name_of(chat);
        tx.release_stick_bottom(transcript.clone());
        tx.scroll_center_in_instant(transcript, said.id.to_string());
        self.light(&said.id, tx);
    }

    /// Asks for a reply that goes by what is written, which stays where it is.
    fn guide(&mut self, kind: Kind, tx: &mut Tx) {
        let steer = self.line.words().to_owned();
        if steer.is_empty() || self.held().is_some() {
            return;
        }
        self.line.returns = true;
        self.to_the_end(tx);
        self.act(Act::Write { kind, steer });
    }

    /// Makes what is written a guide, which goes with every reply.
    fn pin(&mut self) {
        const LONGEST: usize = 48;
        let text = self.line.words().to_owned();
        if text.is_empty() {
            return;
        }
        // The chip shows its name, and a short note is its own.
        let name = match text.char_indices().nth(LONGEST) {
            Some(_) => {
                let end = text.char_indices().nth(LONGEST - 1).map_or(text.len(), |(at, _)| at);
                format!("{}…", js::trim_end(&text[..end]))
            }
            None => text.clone(),
        };
        self.act(Act::Guides(Edit::Add { name: Some(name), text }));
        self.line.draft.text.clear();
    }

    /// Puts a quick command under what is written.
    fn insert(&mut self, words: &str, tx: &mut Tx) {
        let written = js::trim_end(&self.line.draft.text.text);
        let both = if written.is_empty() { words.to_owned() } else { format!("{written}\n{words}") };
        self.line.replace(&both);
        if let Some(chat) = &self.view.chat {
            tx.focus_when_shown(field(&chat.chat), false);
        }
    }

    fn line_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        self.held().is_none() && self.line.offers.key(&mut self.line.draft.text, true, event, tx)
    }
}

/// The composer under a chat.
pub fn view(app: &App, chat: &Transcript, cx: &Cx<App>) -> El {
    let theme = &app.look.theme;
    let line = &app.line;
    let tall = cx.window_height();
    let (begins, room) = app.margin.room(cx.window_width());
    let (left, width) = column(room, WIDEST);
    let caret = cx.caret(&field(&chat.chat)).map(|[x, ..]| x - begins - left);
    if line.width.replace(width) != width || line.caret.replace(caret) != caret {
        // The bright spot goes there, and only this knows where.
        app.wake();
    }

    let acts = |acts: &mut dyn Iterator<Item = El>| row().gap(ACT_GAP).pb(2.0).children(acts);
    let button = |act: Way| match act.why_not {
        Some(why) => button_of(act.sign, act.label, why, theme).disabled(true).opacity(0.4).cursor(Cursor::Default),
        None => pressed(button_of(act.sign, act.label, act.label, theme), act.act, theme),
    };
    let (left, right) = if share(width).1 {
        let label = "Other ways to write";
        let all = pressed(button_of(&icons::MORE, label, label, theme), turn_acts, theme);
        let open = app.popup == Some(Popup::Acts);
        (acts(&mut [all.key(COMMANDS).expanded(open)].into_iter()), None)
    } else {
        let [quick, impersonate, further, guide, swipe, pin] = ways(app, chat).map(button);
        let left = acts(&mut [quick.key(COMMANDS), impersonate, further].into_iter());
        (left, Some(acts(&mut [guide, swipe, pin].into_iter())))
    };
    let written = col().key(PLACE).grow(1.0).min_w(0.0).child(writing(app, chat, TALLEST * tall));
    let whole = row()
        .w_full()
        .items_end()
        .gap(GAP)
        .pb(UNDER)
        .child(line.light.view())
        .child(left)
        .child(written)
        .children(right)
        .child(round(&line.round, chat.live.is_some(), app.held(), theme))
        .children(chat.blocked.is_some().then(|| choose(theme)));
    let whole = col()
        .w(width)
        .children(guides(&chat.guides, app.popup == Some(Popup::Guides), theme))
        .children(trouble(line, theme))
        .child(whole);
    let line = col().w_full().items_center().px(BESIDE).pt(ABOVE).pb(BELOW).child(atmosphere(whole, theme));
    // It is as high as what is in it, at once. Sliding there, an emptied one would show its hint on many lines first.
    line.instant_changes()
}

/// The way out for a chat that nobody can answer. It hangs under the line, in the room that is there.
fn choose(theme: &Theme) -> El {
    words("Choose a model", TextStyle { line_height: 20.8, ..body(13.0, 600.0) }, theme.accent)
        .on_press(|app: &mut App, tx: &mut Tx| app.choose_model(Job::Chat, tx))
        .pin(None, None, Some(0.0), Some(-24.0))
}

/// What is written, and the caret in it.
fn writing(app: &App, chat: &Transcript, tallest: f32) -> El {
    let theme = &app.look.theme;
    let line = &app.line;
    let shown = line.field();
    let placeholder = match (&chat.blocked, &chat.persona) {
        (Some(why), _) => why.to_string(),
        (None, Some(persona)) => format!("Your turn, {}…", persona.name),
        (None, None) => "Your turn…".into(),
    };
    let writing = text_input(shown, WRITING)
        .key(field(&chat.chat))
        .w_full()
        .py(6.0)
        .wrap_anywhere()
        .color(theme.text)
        .placeholder(placeholder, theme.faint)
        .caret(theme.me, theme.selection)
        .spans(inked(&shown.text, &Voice::One(theme.me), Some(theme.accent), theme))
        .no_focus_ring()
        .label_static("Your message")
        .on_submit(|app: &mut App, tx: &mut Tx| app.submit(tx))
        .on_input_key(|app: &mut App, event: &KeyEvent, tx: &mut Tx| app.line_key(event, tx))
        .on_input_selection(|app: &mut App, _: &mut Tx| app.line.offers.moved())
        .on_focus_change(|app: &mut App, focused: bool, _: &mut Tx| {
            app.line.focused = focused;
            if !focused {
                app.line.offers.shut();
            }
        });
    let writing = if chat.live.is_some() {
        // Nobody writes while a model does.
        writing.read_only(true).on_edit(|app: &mut App| app.line.field_mut())
    } else {
        let typed = |app: &mut App, tx: &mut Tx| {
            app.line.light.kick(tx.clock());
            app.line.offers.typed();
            app.line.trouble = None;
        };
        spelled(writing, app, field(&chat.chat), shown, |app| Some(app.line.field_mut()), typed)
    };
    let writing = if chat.blocked.is_some() { writing.disabled(true) } else { writing };
    // Beside a tool there may be room for a word or two, and the hint doesn't get a line for each.
    let writing = if shown.text.is_empty() { writing.max_h(WRITING.line_height + 12.0) } else { writing };
    // Nobody has the caret in what a model writes, so its end is what is new.
    let follow = ScrollSpec { stick_bottom: line.coming.is_some() };
    col().key("scroll").w_full().max_h(tallest).scroll(follow).child(writing)
}

/// Something else that can be done with what is written, or asked of a model.
struct Way<'a> {
    sign: &'static Icon,
    label: &'static str,
    /// What comes of it.
    about: &'static str,
    /// Why it can't be done now.
    why_not: Option<&'a str>,
    act: fn(&mut App, &mut Tx),
}

/// All of them: three go before what is written, and three behind it.
fn ways<'a>(app: &'a App, chat: &Transcript) -> [Way<'a>; 6] {
    let held = app.held();
    let has = !app.line.words().is_empty();
    let last = chat.rows.last();
    let empty = |what: &'static str| (!has).then_some(what);
    let no_reply = |none: &'static str, yours: &'static str| match last {
        None => Some(none),
        Some(last) if last.yours => Some(yours),
        Some(_) => None,
    };
    [
        Way {
            sign: &icons::BOLT,
            label: "Quick commands",
            about: "Puts one of yours into the Line",
            why_not: None,
            act: |app, tx| app.open_sheet(Popup::Commands, tx),
        },
        Way {
            sign: &icons::MASK,
            label: "Impersonate",
            about: "The model writes your next message",
            why_not: held,
            act: |app, _| {
                app.line.returns = true;
                let steer = app.line.draft.text.text.clone();
                app.act(Act::Write { kind: Kind::Impersonate, steer });
            },
        },
        Way {
            sign: &icons::FORWARD,
            label: "Continue",
            about: "The last reply goes on",
            why_not: held.or_else(|| no_reply("This chat has no messages yet.", "The last message is yours.")),
            act: |app, _| app.write(Kind::Continue),
        },
        Way {
            sign: &icons::COMPASS,
            label: "Guide the next reply",
            about: "It goes by what you typed",
            why_not: held.or(empty("Type what should happen, then Guide.")),
            act: |app, tx| app.guide(Kind::Send, tx),
        },
        Way {
            sign: &icons::GUIDED_SWIPE,
            label: "Guided swipe",
            about: "Another take that goes by what you typed",
            why_not: held
                .or_else(|| no_reply("Nothing to swipe yet.", "Waiting on a reply — guide it instead."))
                .or(empty("Type what should happen, then Guided swipe.")),
            act: |app, tx| app.guide(Kind::Swipe, tx),
        },
        Way {
            sign: &icons::PIN,
            label: "Pin as a guide",
            about: "What you typed steers every reply",
            why_not: empty("Type a note, then pin it to steer every reply."),
            act: |app, _| app.pin(),
        },
    ]
}

fn turn_acts(app: &mut App, _: &mut Tx) {
    app.popup = (app.popup != Some(Popup::Acts)).then_some(Popup::Acts);
}

/// All of them in a menu, where there is no room for the buttons.
fn folded(app: &App, chat: &Transcript) -> Vec<El> {
    let theme = &app.look.theme;
    let choices = ways(app, chat).map(|way| match way.why_not {
        Some(why) => popup::no_choice(way.sign, way.label, why, theme),
        None => popup::choice(way.sign, way.label, way.about, theme, way.act),
    });
    let menu = popup::menu(theme, choices).key("menu").w(260.0);
    let menu = popup::beside(menu, COMMANDS, Side::Top, Align::Start, 4.0);
    popup::beneath(app).into_iter().chain([menu]).collect()
}

/// One of the buttons, with nothing that comes of it yet.
fn button_of(sign: &'static Icon, label: &'static str, help: &str, theme: &Theme) -> El {
    el().w(ACT)
        .h(ACT)
        .center()
        .radius(ACT / 2.0)
        .label_static(label)
        .help(help.to_owned())
        .help_above()
        // The caret stays where it is.
        .preserve_focus_on_press(true)
        .keyboard_focus_only()
        .child(icon(sign, icons::SMALL, theme.muted).group_color(theme.me).group_motion(QUICK, QUICK))
}

fn pressed(button: El, act: fn(&mut App, &mut Tx), theme: &Theme) -> El {
    let button = button.hover_group().hover_fill(theme.hover).hover_motion(QUICK, QUICK).cursor(Cursor::Pointer);
    button.on_press(act)
}

/// The round button, which sends, and stops what is being written.
fn round(round: &Round, busy: bool, blocked: Option<&str>, theme: &Theme) -> El {
    let turned = || Anim::new(Curve::tween(0.35, GLIDE));
    let faces = [(&icons::SEND, icons::MEDIUM, theme.me_ink), (&icons::STOP, 14.0, theme.background)];
    let faces = faces.into_iter().zip(&round.signs).map(|((face, size, ink), shown)| {
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .live_opacity(shown.seen.smooth_with(QUICK))
            .live_scale(shown.size.smooth_with(turned()))
            .live_rotation(shown.turn.smooth_with(turned()))
            .child(sign(face, size).color(ink))
    });
    let (label, help) = match blocked {
        _ if busy => ("Stop", "Stop"),
        Some(why) => ("Send", why),
        None => ("Send", "Send (Enter)"),
    };
    let button = el()
        .key("send")
        .w(ROUND)
        .h(ROUND)
        .radius(ROUND / 2.0)
        .live_fill(round.fill.smooth_with(Curve::tween(0.3, Easing::EASE)))
        .label_static(label)
        .help(help.to_owned())
        .help_above()
        .preserve_focus_on_press(true)
        .keyboard_focus_only()
        .children(faces);
    if blocked.is_some() && !busy {
        return button.disabled(true).opacity(0.35).cursor(Cursor::Default);
    }
    let moves = Anim::new(Curve::tween(0.3, GLIDE));
    // The rest of the composer changes at once, and it still swells.
    let button = button.hover_scale(1.06).press_scale(0.94).hover_motion(moves, moves).animated_changes();
    button.cursor(Cursor::Pointer).on_press(|app: &mut App, tx: &mut Tx| {
        if app.view.chat.as_ref().is_some_and(|chat| chat.live.is_some()) {
            app.act(Act::Stop);
        } else {
            app.submit(tx);
        }
    })
}

/// What goes with every reply, as long as there is anything, even if none of it is switched on.
fn guides(guides: &[Snippet], open: bool, theme: &Theme) -> Option<El> {
    if guides.is_empty() {
        return None;
    }
    let label = text("GUIDES").font(TextStyle { tracking: 1.575, ..body(10.5, 600.0) });
    let label = label.color(if open { theme.text } else { theme.faint });
    let label = row()
        .key(GUIDES)
        .px(8.0)
        .py(3.0)
        .mr(2.0)
        .radius(12.0)
        .fill(if open { theme.hover } else { Color::TRANSPARENT })
        .expanded(open)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label_static("Guides")
        .help("Manage guides")
        .help_above()
        .on_press(|app: &mut App, tx: &mut Tx| app.open_sheet(Popup::Guides, tx))
        .child(label.group_color(theme.text).group_motion(QUICK, QUICK));
    let chips = guides.iter().filter(|guide| guide.on).map(|guide| {
        let name = if guide.name.is_empty() { &guide.text } else { &guide.name };
        let id = guide.id.clone();
        let remove = el()
            .w(20.0)
            .h(20.0)
            .center()
            .radius(10.0)
            .hover_group()
            .hover_fill(theme.hover)
            .cursor(Cursor::Pointer)
            .label(format!("Remove guide: {name}"))
            .on_press(move |app: &mut App, _: &mut Tx| app.act(Act::Guides(Edit::Remove(id.clone()))))
            .child(icon(&icons::CLOSE, icons::TINY, theme.faint).group_color(theme.text));
        row()
            .key(format!("guide {}", guide.id))
            .h(26.0)
            .max_w(320.0)
            .items_center()
            .gap(6.0)
            .pl(10.0)
            .pr(4.0)
            .radius(13.0)
            .border(1.0, theme.me_line)
            .fill(oklcha(0.1, 0.01, theme.character.hue, 0.55))
            .help(guide.text.clone())
            .help_above()
            .child(icon(&icons::PIN, icons::TINY, theme.me))
            .child(text(name.as_str()).font(body(12.5, 400.0)).color(theme.soft).truncate().min_w(0.0))
            .child(remove)
    });
    Some(row().w_full().flex_wrap().items_center().gap(6.0).mb(12.0).child(label).children(chips))
}

/// Why what was typed went nowhere.
fn trouble(line: &Line, theme: &Theme) -> Option<El> {
    let why = line.trouble.as_deref()?;
    let why = text(why.to_owned()).font(body(13.5, 400.0)).color(theme.soft);
    let why = why.wrap().wrap_anywhere().shrink().min_w(0.0);
    let trouble = row().key("trouble").role("alert").w_full().items_center().gap(8.0).mb(10.0);
    Some(trouble.child(icon(&icons::ALERT, icons::SMALL, theme.danger)).child(why))
}

/// Somebody with several colours has them behind what they write.
fn atmosphere(whole: El, theme: &Theme) -> El {
    let Some([first, second, third]) = theme.your_lights else { return whole };
    whole.shape_with(move |[w, h], _| {
        [([0.5, 1.0], third), ([1.0, 1.0], second), ([0.0, 1.0], first)]
            .iter()
            .fold(Shape::new(), |shape, (at, color)| {
                shape.rect_gradient([0.0, 0.0, w, h], light([w, h], *at, *color, 0.7))
            })
    })
}

/// What lies over everything else: what is on offer while somebody writes, and what was opened.
pub fn over(app: &App, cx: &Cx<App>) -> Vec<El> {
    let line = &app.line;
    let window = [cx.window_width(), cx.window_height()];
    let writes = app.view.chat.is_some() && line.focused && app.held().is_none();
    let offer = writes.then(|| line.offers.open(&line.draft.text, true)).flatten();
    let offers = offer.map(|offer| {
        let size = [share(line.width.get()).0, window[1]];
        line.offers.view(&offer, PLACE, size, &app.look.theme, |app, n, _| {
            app.line.offers.press(&mut app.line.draft.text, true, n);
        })
    });
    let acts = app.view.chat.as_ref().filter(|_| app.popup == Some(Popup::Acts)).map(|chat| folded(app, chat));
    offers.into_iter().chain(acts.into_iter().flatten()).chain(sheets::open(app, window)).collect()
}
