//! How the Co-Creators work: which samplers they write with, what they are told, and which models
//! they are. What they are told has a sheet of its own as well, with room to write in.

use rune::{Color, El, TextEdit, Tx, col, el, row, text};
use serde_json::Value;
use wackchatter_engine::cocreator::Kind;
use wackchatter_engine::session::Session;
use wackchatter_engine::workshop::Told;
use wackchatter_engine::{Command, Picked, Work};
use wackchatter_library::Job;

use crate::app::App;
use crate::choice::Choices;
use crate::controls::{self, FIELD, few, field, hint, labelled, lines, plain, scrolls, select, toggle};
use crate::icons::{self, icon};
use crate::popup::{self, Popup};
use crate::theme::{Theme, body, display};

const WIDTH: f32 = 440.0;
/// How wide the sheet is that only has the instructions, and how tall they get beside everything else.
const ROOMY: f32 = 660.0;
const LOW: f32 = 210.0;
/// The buttons that open it, on the page of sessions and in one.
pub const INSTRUCTIONS: &str = "instructions";

#[derive(Default)]
pub struct State {
    /// What is so in every session is shown, and not what is in this one.
    all: bool,
    /// This session has instructions of its own, or somebody is about to give it some.
    own: bool,
    /// What is typed as the instructions of this session, of all of them, and for analysing examples.
    texts: [TextEdit; 3],
    /// The last of them is on screen, and not the one before.
    analyses: bool,
    /// Which of the two is told, where no session says so.
    kind: Kind,
}

/// Whose words are changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Of {
    Session,
    All,
    Analysis,
}

impl Of {
    const fn key(self) -> &'static str {
        match self {
            Self::Session => "instructions of this session",
            Self::All => "instructions of all sessions",
            Self::Analysis => "how examples are analysed",
        }
    }
}

/// What the settings call the words for a kind.
const fn place(kind: Kind) -> &'static str {
    match kind {
        Kind::Card => "instructions",
        Kind::Preset => "presetInstructions",
    }
}

impl App {
    pub fn open_setup(&mut self, _: &mut Tx) {
        if self.popup == Some(Popup::Setup) {
            self.popup = None;
            return;
        }
        if let Some(kind) = self.session().map(|session| session.kind) {
            self.read_instructions(kind);
            self.popup = Some(Popup::Setup);
        }
    }

    /// Opens what they are told: the one of this session, or whichever is listed.
    pub fn open_instructions(&mut self, tx: &mut Tx) {
        if self.popup == Some(Popup::Instructions) {
            self.popup = None;
            return;
        }
        let kind = self.session().map(|session| session.kind).or(self.cocreator.only);
        self.read_instructions(kind.unwrap_or_default());
        // Whoever gave this session words of its own sees those.
        self.cocreator.setup.all = !self.cocreator.setup.own;
        self.popup = Some(Popup::Instructions);
        tx.focus_when_shown(if self.cocreator.setup.all { Of::All } else { Of::Session }.key(), false);
    }

    /// Has the fields say what holds now.
    fn read_instructions(&mut self, kind: Kind) {
        let all = told(self, kind).text.clone();
        let session = self.session().cloned();
        let own = session.as_ref().and_then(|session| session.set.get("instructions")?.as_str());
        let texts = [own.unwrap_or(&all), &all, &self.view.desk.workshop.analysis.text].map(TextEdit::new);
        self.cocreator.setup = State { own: own.is_some(), texts, kind, ..State::default() };
    }

    /// Whom the instructions on screen are for.
    fn instructed(&self) -> Kind {
        self.session().map_or(self.cocreator.setup.kind, |session| session.kind)
    }

    fn set_up(&self, place: &str, value: Value) {
        self.send(Command::Set { place: format!("coCreator/{place}"), value });
    }

    /// Has what is typed there be so from the next message on.
    fn instruct(&mut self, of: Of) {
        let kind = self.instructed();
        let text = self.cocreator.setup.texts[of as usize].text.trim().to_owned();
        let text = if text.is_empty() { Value::Null } else { text.into() };
        match of {
            Of::Session => _ = self.work(Work::Set { what: "instructions".into(), to: text }),
            Of::All => self.set_up(place(kind), text),
            Of::Analysis => self.set_up("analysisPrompt", text),
        }
    }

    /// Goes back to the words the app came with. What somebody wrote for 3.x would come up again.
    fn uninstruct(&mut self, of: Of) {
        let kind = self.instructed();
        match of {
            Of::Session => {}
            Of::All => {
                self.set_up(place(kind), Value::Null);
                if kind == Kind::Card {
                    self.set_up("systemPrompt", Value::Null);
                }
            }
            Of::Analysis => self.set_up("analysisPrompt", Value::Null),
        }
        let text = match of {
            Of::Analysis => wackchatter_engine::cocreator::ANALYSIS.trim(),
            _ if kind == Kind::Card => wackchatter_engine::cocreator::CARD.trim(),
            _ => "",
        };
        controls::refill(&mut self.cocreator.setup.texts[of as usize], text);
    }

    fn follow_all(&mut self) {
        let all = self.session().map(|session| told(self, session.kind).text.clone()).unwrap_or_default();
        controls::refill(&mut self.cocreator.setup.texts[Of::Session as usize], &*all);
        self.cocreator.setup.own = false;
        self.work(Work::Set { what: "instructions".into(), to: Value::Null });
    }
}

fn told(app: &App, kind: Kind) -> &Told {
    let workshop = &app.view.desk.workshop;
    match kind {
        Kind::Card => &workshop.card,
        Kind::Preset => &workshop.preset,
    }
}

pub fn sheet(app: &App, session: &Session, tall: f32) -> El {
    let theme = &app.look.theme;
    let state = &app.cocreator.setup;
    let name = text("Setup").font(display(16.0, 700.0)).color(theme.text).nowrap();
    let which = few(
        "Which sessions this is about",
        [("This session", !state.all), ("Every session", state.all)],
        theme,
        |app, n, _| app.cocreator.setup.all = n == 1,
    );
    let head = row().w_full().items_center().justify_between().px(18.0).child(name).child(which);
    let page = if state.all { every(app, session) } else { this(app, session) };
    let page = col().w_full().px(18.0).gap(16.0).children(page);
    let page = scrolls(
        col()
            .key(if state.all { "every" } else { "this" })
            .w_full()
            .max_h(f32::min(0.74 * tall, tall - 170.0))
            .child(page),
        theme,
    );
    popup::sheet(theme, WIDTH, 0.0).py(15.0).gap(14.0).role("dialog").label_static("Setup").child(head).child(page)
}

/// Only what they are told, with room to read it and to write something else.
pub fn instructions(app: &App, tall: f32) -> El {
    let theme = &app.look.theme;
    let state = &app.cocreator.setup;
    let session = app.session();
    let kind = app.instructed();
    let name = text("Instructions").font(display(20.0, 750.0)).color(theme.text).nowrap();
    let which = if session.is_some() {
        let sides = [("Every session", state.all), ("Only this one", !state.all)];
        Some(few("Which sessions this is about", sides, theme, |app, n, _| app.cocreator.setup.all = n == 0))
    } else {
        // A page that lists only one kind is about that one.
        app.cocreator.only.is_none().then(|| {
            let sides = [("Characters", kind == Kind::Card), ("Presets", kind == Kind::Preset)];
            few("Which Co-Creator", sides, theme, |app, n, _| {
                app.read_instructions([Kind::Card, Kind::Preset][n]);
                app.cocreator.setup.all = true;
            })
        })
    };
    let head = row().w_full().min_h(32.0).items_center().justify_between().child(name).children(which);
    let about = match kind {
        Kind::Card => {
            "How the Co-Creator goes about your characters. Put in what you like: tone, length, formatting, what to \
             avoid. How to work on a card is told to it separately, so nothing here can break that."
        }
        Kind::Preset => {
            "What the Co-Creator should know about how you like your presets. How to work on one is told to it \
             separately, so nothing here can break that."
        }
    };
    let all = state.all || session.is_none();
    let stands = session.and_then(|session| session.set.get("instructions")?.as_str());
    let tallest = (tall * 0.52).clamp(180.0, 520.0);
    let words = if all {
        let told = told(app, kind);
        writes(app, Of::All, &told.text, Some(told), tallest)
    } else {
        writes(app, Of::Session, stands.unwrap_or(&told(app, kind).text), None, tallest)
    };
    let begun = session.is_some_and(|session| !session.talk.is_empty());
    let note = if begun {
        Some("With other instructions, the model reads all of this conversation anew once.")
    } else {
        (all && session.is_none()).then_some("They count from the next message on, in every session without its own.")
    };
    let sheet = popup::sheet(theme, ROOMY.min(app.window.get() - 32.0), 22.0).gap(14.0);
    sheet
        .role("dialog")
        .label_static("Instructions")
        .child(head)
        .child(hint(about, theme))
        .child(words)
        .children(note.map(|note| hint(note, theme)))
}

/// The preset whose samplers it writes with, to be picked.
fn samplers(app: &App, session: &Session, all: bool) -> El {
    let theme = &app.look.theme;
    let of_chats = app.view.bench.name.as_ref().map(|name| format!(" ({name})")).unwrap_or_default();
    let follows = format!("Just as in your chats{of_chats}");
    let everywhere = app.view.desk.workshop.samplers.as_deref();
    let (alone, in_short) = match session.kind {
        Kind::Card => (format!("As freely as your chats{of_chats}"), "as freely as your chats"),
        Kind::Preset => ("Steady, for exact changes".to_owned(), "steady, for exact changes"),
    };
    let usual = format!("As in every session ({})", everywhere.unwrap_or(in_short));
    let here = session.set.get("preset");
    let is_usual = everywhere.is_none() && (all || here.is_none());
    let chosen = match (all, here) {
        (true, _) => everywhere.map_or_else(|| alone.clone(), str::to_owned),
        (false, Some(Value::String(name))) => name.clone(),
        (false, Some(Value::Bool(false))) => follows.clone(),
        _ => usual.clone(),
    };
    let first: Vec<String> = if all { vec![alone] } else { vec![usual, follows] };
    let key = if all { "samplers of every session" } else { "samplers of this session" };
    let now = chosen.clone();
    let picks = select(key, "Samplers", &chosen, app, move |app| {
        let names: Vec<String> = first.iter().cloned().chain(app.view.bench.names.iter().cloned()).collect();
        let at = names.iter().position(|name| *name == now);
        let (before, picked) = (first.len(), names.clone());
        Choices::new(names, at, move |app, n, _| {
            let name = (n >= before).then(|| picked[n].clone().into());
            if all {
                app.set_up("presetId", name.unwrap_or(Value::Null));
            } else {
                // The first is to have nothing of its own.
                let to = name.unwrap_or(if n == 0 { Value::Null } else { false.into() });
                app.work(Work::Set { what: "preset".into(), to });
            }
        })
    });
    let about = if is_usual {
        "How freely it writes. Penalties for repetition are left out, because it has to quote your words to change \
         them."
    } else {
        "How freely it writes. A preset’s prompts are for your chats, and it never sees them."
    };
    labelled("Samplers", picks, Some(about), theme)
}

fn this(app: &App, session: &Session) -> Vec<El> {
    let theme = &app.look.theme;
    let state = &app.cocreator.setup;
    let about = match session.kind {
        Kind::Card => "What it is told about writing characters, in this session only.",
        Kind::Preset => "What it is told besides how presets work, in this session only.",
    };
    let own = toggle("Instructions of its own", about, state.own, theme, |app| {
        if app.cocreator.setup.own {
            app.follow_all();
        } else {
            app.cocreator.setup.own = true;
        }
    });
    let stands = session.set.get("instructions").and_then(Value::as_str).unwrap_or_default();
    let words = state.own.then(|| writes(app, Of::Session, stands, None, LOW));
    let note = (state.own && !session.talk.is_empty())
        .then(|| hint("With other instructions, the model reads all of this conversation anew once.", theme));
    vec![samplers(app, session, false), col().w_full().gap(8.0).child(own).children(words).children(note)]
}

fn every(app: &App, session: &Session) -> Vec<El> {
    let theme = &app.look.theme;
    let state = &app.cocreator.setup;
    let workshop = &app.view.desk.workshop;
    let desk = &app.view.desk;
    let is_card = session.kind == Kind::Card;
    let who = |job: Job, picked: Option<&Picked>, otherwise: &str| {
        let name = picked.map_or(otherwise, |picked| &*picked.name);
        model(job, name, theme)
    };
    let bench = (!is_card).then(|| who(Job::Bench, workshop.bench.as_ref(), "As in your chats"));
    let models = col()
        .w_full()
        .radius(14.0)
        .fill(theme.raised)
        .child(who(Job::Cocreator, desk.creator.as_ref(), "None yet"))
        .child(who(Job::SideChat, workshop.side.as_ref(), "None yet"))
        .children(bench);
    let shows = toggle(
        "Show what it writes while it writes",
        "Without this you see a change once it is there.",
        workshop.reveals,
        theme,
        |app| {
            let shows = app.view.desk.workshop.reveals;
            app.set_up("streaming", (!shows).into());
        },
    );
    let (of, told) =
        if state.analyses && is_card { (Of::Analysis, &workshop.analysis) } else { (Of::All, told(app, session.kind)) };
    let label = text("Instructions").font(body(13.0, 500.0)).color(theme.muted);
    let which = is_card.then(|| {
        let sides = [("Writing", of == Of::All), ("Analysing examples", of == Of::Analysis)];
        few("Which instructions", sides, theme, |app, n, _| app.cocreator.setup.analyses = n == 1)
    });
    let head = row().w_full().items_center().justify_between().child(label).children(which);
    let words = col().w_full().gap(8.0).child(head).child(writes(app, of, &told.text, Some(told), LOW));
    let models = col().w_full().gap(8.0).child(text("Models").font(body(13.0, 500.0)).color(theme.muted)).child(models);
    vec![models, samplers(app, session, true), shows, words]
}

/// A model that does something, to be pressed for another one.
fn model(job: Job, name: &str, theme: &Theme) -> El {
    let label = match job {
        Job::SideChat => "Side chat",
        Job::Bench => "Bench",
        _ => "Co-Creator",
    };
    row()
        .key(format!("model of the {label}"))
        .w_full()
        .h(40.0)
        .items_center()
        .gap(8.0)
        .px(13.0)
        .radius(14.0)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(controls::QUICK, controls::QUICK)
        .cursor(rune::Cursor::Pointer)
        .label(format!("{label}: {name}. Pick another model"))
        .on_press(move |app: &mut App, tx: &mut Tx| app.choose_model(job, tx))
        .child(text(label).font(body(13.5, 400.0)).color(theme.soft).nowrap())
        .child(el().grow(1.0))
        .child(text(name.to_owned()).font(body(13.5, 500.0)).color(theme.text).truncate().shrink().min_w(0.0))
        .child(icon(&icons::CHEVRON_RIGHT, icons::TINY, theme.faint).group_color(theme.text))
}

/// Words for a model, to be read and changed. `stands` is what holds now.
fn writes(app: &App, of: Of, stands: &str, told: Option<&Told>, tallest: f32) -> El {
    let theme = &app.look.theme;
    let edit = &app.cocreator.setup.texts[of as usize];
    let hint = match of {
        Of::Analysis => "What to ask about the examples",
        _ => "What it should know about how you like things written",
    };
    // The frame stays where it is while the words in it scroll.
    let field = lines(field(edit, of.key(), FIELD, hint, theme), FIELD, 4.0, theme)
        .label_static(of.key())
        .fill(Color::TRANSPARENT)
        .border(0.0, Color::TRANSPARENT)
        .no_focus_ring()
        .spellcheck(false)
        .on_edit(move |app: &mut App| &mut app.cocreator.setup.texts[of as usize]);
    let field = scrolls(col().key(format!("scrolls {}", of.key())).w_full().max_h(tallest).child(field), theme);
    let field = col().w_full().radius(12.0).fill(theme.raised).border(1.0, theme.line).clip_rounded(12.0).child(field);
    let field = field.focus_within_ring(1.0, -1.0, theme.accent_line);
    let is_new = edit.text.trim() != stands.trim();
    let apply = plain(None, "Apply", theme).on_press(move |app: &mut App, _: &mut Tx| app.instruct(of));
    let apply = if is_new { apply } else { controls::off(apply) };
    let own = told.filter(|told| told.own || is_new).map(|_| {
        plain(None, "Back to the built-in ones", theme).on_press(move |app: &mut App, _: &mut Tx| app.uninstruct(of))
    });
    let stand = match told {
        Some(told) if told.own => "Yours",
        Some(_) if of == Of::All && told.is_some_and(|told| told.text.is_empty()) => "None",
        Some(_) => "Built-in",
        None => "",
    };
    let stand = text(stand).font(body(12.0, 400.0)).color(theme.faint).nowrap();
    let foot = row().w_full().items_center().gap(8.0).child(stand).child(el().grow(1.0)).children(own).child(apply);
    col().w_full().gap(8.0).child(field).child(foot)
}

#[cfg(any(debug_assertions, test))]
impl App {
    pub fn show_every_session(&mut self) {
        self.cocreator.setup.all = true;
    }
}
