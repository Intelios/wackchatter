//! The island opened on the models: which one writes, how hard it thinks, and what each can hold and
//! costs.

mod lines;

use std::borrow::Cow;
use std::cell::RefCell;
use std::sync::Arc;

use rune::{
    Anim, Beat, Curve, Cx, El, GrowthSpec, Key, KeyEvent, LoopSpec, Sequence, TextEdit, TextStyle, Tx, col, el, oklcha,
    row, text,
};
use serde_json::Value;
use wackchatter_engine::cocreator::Kind;
use wackchatter_engine::model::{Level, Own};
use wackchatter_engine::models::{Market, Price};
use wackchatter_engine::{Cached, Choose, Command, Picked, Play, Work};
use wackchatter_library::{Job, Pick, Thinks};

use self::lines::{Choice, Head, Line, dollars, lines, tokens};
use super::options::{self, count, feet, foot, head, hovers, list, pill, seek};
use super::{over, pane};
use crate::app::App;
use crate::brands::logo;
use crate::controls::{QUICK, off, segments, words};
use crate::icons::{self, icon};
use crate::popup::Pane;
use crate::theme::{Theme, body};

/// The field's key.
const FIELD: &str = "models";
const WIDE: f32 = 520.0;
/// A column of numbers.
const COLUMN: f32 = 52.0;
/// How tall a model and a heading are, with the room to the next one.
const MODEL: f32 = 48.0;
const HEAD: f32 = 32.0;
/// Every digit as wide as the others.
const EVEN: [([u8; 4], u16); 1] = [(*b"tnum", 1)];
/// How long the list gets, and how much of the window it may take.
const TALLEST: f32 = 460.0;
const SHARE: f32 = 0.56;
/// Everything over and under the list.
const REST: f32 = 330.0;

/// What a model is picked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wants {
    Job(Job),
    /// To have it play in the Arena.
    Entrant,
}

#[derive(Default)]
pub struct Models {
    edit: TextEdit,
    /// The line Return picks, once somebody went there with the arrows.
    hot: Option<usize>,
    kept: RefCell<Option<Kept>>,
}

/// The lines, and what they were made of.
struct Kept {
    market: Arc<Market>,
    typed: String,
    lines: Arc<[Line]>,
    /// Another number for other lines.
    version: u64,
}

impl App {
    /// Opens the models, to pick one for something.
    pub fn choose_model(&mut self, job: Job, tx: &mut Tx) {
        self.open_models(Pane::Model(job), tx);
    }

    /// The same, to add one to the Arena's pool.
    pub fn choose_entrant(&mut self, tx: &mut Tx) {
        self.open_models(Pane::Entrant, tx);
    }

    fn open_models(&mut self, pane: Pane, tx: &mut Tx) {
        self.open_island(pane, tx);
        self.island.models.edit = TextEdit::default();
        self.island.models.hot = None;
        self.send(Command::Models(Choose::Look { again: false }));
        tx.focus_when_shown(FIELD, false);
    }

    /// Looks for a model as if somebody had typed this.
    #[cfg(any(debug_assertions, test))]
    pub fn look_for_model(&mut self, words: &str) {
        self.island.models.edit = TextEdit::new(words);
        self.island.models.hot = None;
    }

    /// The same, on the models of this connection.
    pub fn choose_model_on(&mut self, job: Job, connection: &str, tx: &mut Tx) {
        self.choose_model(job, tx);
        let first = format!("{connection} ");
        let (lines, _) = self.models();
        self.island.models.hot = lines.iter().position(|line| line.pick().is_some() && line.key().starts_with(&first));
    }

    /// What there is to pick from now, and a number that is another whenever that is.
    fn models(&self) -> (Arc<[Line]>, u64) {
        let models = &self.island.models;
        let mut kept = models.kept.borrow_mut();
        let typed = &models.edit.text;
        if let Some(kept) =
            kept.as_ref().filter(|kept| Arc::ptr_eq(&kept.market, &self.view.market) && kept.typed == *typed)
        {
            return (Arc::clone(&kept.lines), kept.version);
        }
        let version = kept.as_ref().map_or(0, |kept| kept.version + 1);
        let lines: Arc<[Line]> = lines(&self.view.market, typed).into();
        *kept = Some(Kept {
            market: Arc::clone(&self.view.market),
            typed: typed.clone(),
            lines: Arc::clone(&lines),
            version,
        });
        (lines, version)
    }

    /// The line Return picks: where the arrows went, or the first one that was found.
    fn hot_model(&self, lines: &[Line]) -> Option<usize> {
        let models = &self.island.models;
        let first = || lines.iter().position(|line| line.pick().is_some());
        models.hot.filter(|at| *at < lines.len()).or_else(|| first().filter(|_| !models.edit.text.trim().is_empty()))
    }

    fn model_key(&mut self, wants: Wants, event: &KeyEvent, tx: &mut Tx) -> bool {
        let (lines, _) = self.models();
        let hot = self.hot_model(&lines);
        let is_one = |at: &usize| lines[*at].pick().is_some();
        match event.key {
            Key::Down => {
                let next = (hot.map_or(0, |at| at + 1)..lines.len()).find(is_one);
                self.island.models.hot = next.or(hot);
            }
            Key::Up => {
                let before = (0..hot.unwrap_or(0)).rfind(is_one);
                self.island.models.hot = before.or(hot);
            }
            Key::Enter => match hot.and_then(|at| lines[at].pick()) {
                Some(pick) => self.take_model(wants, pick.clone(), tx),
                None => self.leave_models(wants, tx),
            },
            _ => return false,
        }
        true
    }

    /// The model that does something here, as it was picked.
    pub fn model_at(&self, job: Job) -> Option<&Picked> {
        let desk = &self.view.desk;
        match job {
            Job::Cocreator => self.session().map_or(desk.creator.as_ref(), |session| session.model.as_ref()),
            Job::SideChat => desk.workshop.side.as_ref(),
            Job::Bench => self.session().and_then(|session| session.trials.as_ref()?.model.as_ref()),
            _ => desk.model.as_ref(),
        }
    }

    fn take_model(&mut self, wants: Wants, pick: Pick, tx: &mut Tx) {
        match wants {
            Wants::Job(job) => self.pick_model(job, Some(pick)),
            Wants::Entrant => {
                self.play(Play::Add(pick));
                self.leave_models(wants, tx);
            }
        }
    }

    /// Goes back to wherever a model was asked for.
    fn leave_models(&mut self, wants: Wants, tx: &mut Tx) {
        match wants {
            Wants::Job(_) => self.fold_island(tx),
            Wants::Entrant => self.open_island(Pane::Pool, tx),
        }
    }

    fn pick_model(&mut self, job: Job, pick: Option<Pick>) {
        if job == Job::Cocreator && self.session().is_some_and(|session| session.set.contains_key("model")) {
            // One session may have been held with another model than the rest. Whoever picks one here
            // means this one.
            self.work(Work::Set { what: "model".into(), to: Value::Null });
        }
        self.send(Command::Models(Choose::Pick { job, pick }));
    }
}

/// What a level is called.
pub const fn level(own: Own) -> &'static str {
    match own {
        Own::Auto => "Auto",
        Own::At(Level::Off) => "Off",
        Own::At(Level::Minimal) => "Minimal",
        Own::At(Level::Low) => "Low",
        Own::At(Level::Medium) => "Medium",
        Own::At(Level::High) => "High",
        Own::At(Level::Xhigh) => "Extra high",
        Own::At(Level::Max) => "Max",
    }
}

const fn title(wants: Wants) -> &'static str {
    let Wants::Job(job) = wants else { return "Add a model to the pool" };
    match job {
        Job::Chat => "The model for your chats",
        Job::Summary => "The model for summaries",
        Job::Cocreator => "The model for Co-Creators",
        Job::SideChat => "The model for side chats",
        Job::Bench => "The model for the bench",
    }
}

pub fn view(app: &App, wants: Wants, cx: &Cx<App>) -> El {
    let theme = &app.look.theme;
    let market = &app.view.market;
    let search = &app.island.models;
    let field = options::field(&search.edit, FIELD, "Search models", "Search models, or type a model id", theme)
        .controls("list")
        .on_edit(|app: &mut App| &mut app.island.models.edit)
        .on_input_key(move |app: &mut App, event: &KeyEvent, tx: &mut Tx| app.model_key(wants, event, tx))
        .on_input_change(|app: &mut App, _: &mut Tx| app.island.models.hot = None);
    let (lines, version) = app.models();
    let hot = app.hot_model(&lines);
    let tallest = (cx.window_height() * SHARE).min(cx.window_height() - REST).clamp(120.0, TALLEST);
    let list = if lines.is_empty() { nothing(app, theme) } else { models(lines, version, hot, wants, tallest) };
    let chat = match wants {
        Wants::Job(job @ (Job::Chat | Job::Cocreator)) => Some(effort(app, job, theme)),
        _ => None,
    };
    let done = pill(&icons::CHECK, "Done", theme);
    let done = done.on_press(move |app: &mut App, tx: &mut Tx| app.leave_models(wants, tx));
    let keys = feet([foot("↑ ↓ models, Return selects", theme), foot("Esc closes", theme), done]);
    pane(WIDE)
        .child(head(title(wants), None, theme))
        .children(chat)
        .child(seek(field, Some(refresh(market, app.still.get(), theme)), theme))
        // What is found is there at once: it changes with every letter.
        .child(list.instant_changes())
        .child(keys)
}

/// Asks everybody again.
fn refresh(market: &Market, still: bool, theme: &Theme) -> El {
    const TURNS: &[Beat] = &[Beat::new(0.0), Beat::new(1.0).rotate(std::f32::consts::TAU)];
    let asking = market.learning || market.connections.iter().any(|source| source.asking);
    let sign = icon(&icons::REFRESH, icons::SMALL, theme.faint).group_color(theme.text);
    let sign = if asking && !still { sign.looping(LoopSpec::sequence(Sequence::new(TURNS).repeating())) } else { sign };
    let help = match &market.ignorant {
        Some(why) => format!("Fetch the model lists again. Names and prices are the ones it had: {why}"),
        None => "Fetch every connection's model list again, and names and prices from models.dev".into(),
    };
    el().w(30.0)
        .h(30.0)
        .center()
        .radius(15.0)
        .mr(-6.0)
        .hover_group()
        .hover_fill(over())
        .hover_motion(QUICK, QUICK)
        .preserve_focus_on_press(true)
        .label_static("Fetch the model lists again")
        .help(help)
        .on_press(|app: &mut App, _: &mut Tx| app.send(Command::Models(Choose::Look { again: true })))
        .child(sign)
}

/// How hard the model thinks, and how much of what it reads is still in the provider's cache.
fn effort(app: &App, job: Job, theme: &Theme) -> El {
    let small = |words: String| text(words).font(body(11.0, 400.0)).color(theme.faint).wrap();
    let picked = app.model_at(job);
    let (at, cached) = match (job, app.session()) {
        (Job::Cocreator, Some(session)) => {
            let at = if session.kind == Kind::Card { Thinks::Card } else { Thinks::Preset };
            (at, Some(session.cached))
        }
        (Job::Cocreator, None) => (Thinks::Card, None),
        _ => (Thinks::Chat, app.view.chat.as_ref().map(|chat| chat.cached)),
    };
    let set = picked.and_then(|picked| picked.own);
    let label = text("Reasoning effort").font(body(13.0, 400.0)).color(theme.muted).nowrap();
    let name = picked.map(|picked| {
        let dot = text("·").font(body(13.0, 400.0)).color(theme.muted).nowrap().mx(4.0);
        [dot, text(&*picked.name).font(body(13.0, 400.0)).color(theme.text).truncate().shrink().min_w(0.0)]
    });
    let reset = words("Use preset", body(11.0, 400.0), theme.faint);
    let reset = match picked.filter(|_| set.is_some()) {
        Some(Picked { pick, .. }) => {
            let pick = pick.clone();
            reset.on_press(move |app: &mut App, _: &mut Tx| {
                app.send(Command::Models(Choose::Think { at, pick: pick.clone(), own: None }));
            })
        }
        None => off(reset).help("Already using the preset default"),
    };
    let top = row()
        .w_full()
        .items_center()
        .gap(12.0)
        .child(row().grow(1.0).min_w(0.0).child(label).children(name.into_iter().flatten()))
        .child(reset);

    let levels = picked.filter(|picked| !picked.levels.is_empty()).map(|picked| {
        let of = picked.preset.1;
        let all = std::iter::once(Own::Auto).chain(picked.levels.iter().map(|one| Own::At(*one)));
        let all: Vec<Own> = all.collect();
        let shown = all.iter().map(|own| (level(*own), set == Some(*own), set.is_none() && *own == of));
        let (all, pick) = (all.clone(), picked.pick.clone());
        segments("Reasoning effort", shown, theme, move |app, n, _| {
            app.send(Command::Models(Choose::Think { at, pick: pick.clone(), own: Some(all[n]) }));
        })
    });
    let about = match picked {
        None => "Choose a model to set its reasoning effort.".into(),
        Some(picked) if picked.levels.is_empty() => format!("{} answers without reasoning first.", picked.name),
        Some(Picked { own: None, preset, .. }) => {
            format!("Using preset: {}. Choose a level to remember it for this model.", level(preset.1))
        }
        Some(Picked { own: Some(Own::Auto), .. }) => "Remembered for this model. Auto sends no effort.".into(),
        Some(_) => "Remembered for this model.".into(),
    };
    col()
        .w_full()
        .gap(8.0)
        .pt(4.0)
        .px(4.0)
        .pb(12.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.line)
        .child(top)
        .children(levels)
        .child(small(about))
        .children(cached.map(|cached| cache(cached, if job == Job::Chat { "chat" } else { "session" }, theme)))
}

/// How much of the last prompts the provider read from its cache.
pub fn cache(cached: Option<Cached>, whole: &str, theme: &Theme) -> El {
    let font = body(11.0, 400.0);
    let (short, long) = share(cached, whole);
    let color = if cached.is_some() { theme.text } else { theme.faint };
    row()
        .w_full()
        .items_center()
        .justify_between()
        .gap(12.0)
        .help(long)
        .child(text("Cache").font(font).color(theme.muted))
        .child(text(short).font(font).font_features(EVEN).color(color).nowrap())
}

/// The same in words: a short line, and the counts behind it.
fn share(cached: Option<Cached>, whole: &str) -> (String, String) {
    let Some(Cached { last, lately, replies }) = cached else {
        let when = "Shown once a reply's provider reports how much of the prompt it read from its cache.";
        return ("Not reported yet".into(), when.into());
    };
    let number = |tokens: u64| count(usize::try_from(tokens).unwrap_or(usize::MAX), "");
    let of = |share: wackchatter_engine::Prompt| {
        format!("{}of {}", number(share.cached), number(share.prompt).trim_end_matches('s'))
    };
    let first = format!("Last reply: {}prompt tokens read from cache.", of(last));
    if replies < 2 {
        return (format!("Last reply {}%", last.percent()), first);
    }
    let what = if replies >= Cached::LATELY { "last 10".to_owned() } else { format!("this {whole}") };
    let short = format!("Last reply {}% · {what} {}%", last.percent(), lately.percent());
    let what = if replies >= Cached::LATELY { "Last 10".to_owned() } else { format!("This {whole}") };
    (short, format!("{first}\n{what}: {}over {replies} replies.", of(lately)))
}

/// What there is instead of a list.
fn nothing(app: &App, theme: &Theme) -> El {
    let typed = app.island.models.edit.text.trim();
    if app.view.market.connections.is_empty() {
        let add = pill(&icons::PLUS, "New connection", theme);
        let add = add.on_press(|app: &mut App, tx: &mut Tx| app.add_connection(tx));
        return feet([foot("A connection says who runs the models.", theme), add]);
    }
    feet([foot(format!("Nothing matches “{typed}”."), theme)])
}

fn models(lines: Arc<[Line]>, version: u64, hot: Option<usize>, wants: Wants, tallest: f32) -> El {
    let heads: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| matches!(line, Line::Head(head) if !head.inner))
        .map(|(at, _)| at)
        .collect();
    let lit = hot.map(|at| lines[at].key().to_owned());
    let (keys, heights) = (Arc::clone(&lines), Arc::clone(&lines));
    let rows = col()
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            lines.len(),
            MODEL,
            move |_: &App, at| Cow::Owned(keys[at].key().to_owned()),
            move |app: &App, at| line(app, &lines[at], hot == Some(at), at == 0, wants),
        )
        .virtual_rows_version(version)
        .virtual_row_heights(move |_: &App, at| match &heights[at] {
            Line::Head(_) => Some(HEAD),
            Line::Model(_) => Some(MODEL),
            // It has as many lines as it needs.
            Line::Note { .. } => None,
        })
        .virtual_row_heights_version(version)
        .virtual_sticky_headers(heads)
        .virtual_selected_row(lit.as_deref())
        .reveal_selected(true);
    list(tallest).role("listbox").label_static("Models").child(rows)
}

fn line(app: &App, line: &Line, hot: bool, first: bool, wants: Wants) -> El {
    let theme = &app.look.theme;
    match line {
        Line::Head(head) => heading(head, first, theme),
        Line::Note { words, .. } => {
            let words = text(words.as_str()).font(body(12.0, 400.0)).color(theme.faint).wrap().wrap_anywhere();
            col().w_full().pt(2.0).px(10.0).pb(6.0).child(words)
        }
        Line::Model(choice) => {
            let picked = match wants {
                Wants::Job(job) => app.view.market.pick(job) == Some(&choice.offer.pick),
                Wants::Entrant => false,
            };
            model(choice, hot, picked, wants, theme)
        }
    }
}

/// What the numbers are, over their columns.
fn columns(theme: &Theme) -> El {
    let head = |words| text(words).font(body(11.0, 400.0)).color(theme.faint).nowrap();
    row().children(["context", "in", "out"].map(|words| row().w(COLUMN).justify_end().child(head(words))))
}

fn heading(head: &Head, first: bool, theme: &Theme) -> El {
    let font = TextStyle { tracking: 0.88, ..body(11.0, 400.0) };
    let title = text(head.title.to_uppercase()).font(font).color(theme.faint).truncate().shrink().min_w(0.0);
    let many = text(head.count.to_string()).font(body(11.0, 400.0)).color(theme.faint).nowrap();
    let line = row().w_full().h(HEAD).items_center().gap(6.0).pt(6.0).px(10.0);
    let line = if head.inner { line.pl(20.0) } else { line.fill(theme.island) };
    // They are over the first heading, and over whichever one is held at the top.
    let columns = (!head.inner).then(|| {
        let columns = columns(theme);
        if first { columns } else { columns.stuck_reveal(HEAD) }
    });
    let gap = el().grow(1.0);
    if !head.folds {
        return line.child(title).child(gap).children(columns);
    }
    let (key, open) = (head.key.clone(), !head.open);
    let turn = if head.open { std::f32::consts::FRAC_PI_2 } else { 0.0 };
    let sign = icon(&icons::CHEVRON_RIGHT, icons::TINY, theme.faint).group_color(theme.text);
    line.hover_group()
        .expanded(head.open)
        .label(format!("{}, {}", head.title, count(head.count, "model")))
        .preserve_focus_on_press(true)
        .on_press(move |app: &mut App, _: &mut Tx| {
            app.send(Command::Models(Choose::Fold { group: key.clone(), open }));
        })
        .child(sign.rotate(turn).rotate_motion(Anim::new(Curve::tween(0.2, crate::theme::GLIDE))))
        .child(title.group_color(theme.text))
        .child(many)
        .child(gap)
        .children(columns)
}

fn model(choice: &Choice, hot: bool, picked: bool, wants: Wants, theme: &Theme) -> El {
    let Choice { offer, about, inner, .. } = choice;
    let number = |words: String, quiet: bool| {
        let words = text(words).font(body(12.5, 400.0)).font_features(EVEN);
        let words = words.color(if quiet { theme.faint } else { theme.soft }).nowrap();
        row().w(COLUMN).justify_end().child(words)
    };
    let context = offer.context.map(tokens);
    let prices = match offer.price {
        Price::Unknown => ["–".to_owned(), "–".to_owned()],
        Price::Free => ["free".to_owned(), String::new()],
        Price::Of { read, written } => [dollars(read), dollars(written)],
    };
    let unknown = offer.price == Price::Unknown;
    let numbers = row()
        .child(number(context.clone().unwrap_or_else(|| "–".into()), context.is_none()))
        .children(prices.map(|price| number(price, unknown)));
    let name = text(&*offer.name)
        .font(TextStyle { line_height: 16.9, ..body(13.5, 500.0) })
        .color(if picked { theme.accent } else { theme.text })
        .truncate();
    // Whoever picks one to write with has no use for that.
    let cant = offer.no_tools && wants == Wants::Job(Job::Cocreator);
    let about =
        if cant { Cow::Owned(format!("Can’t make changes · {about}")) } else { Cow::Borrowed(about.as_str()) };
    let about = text(about).font(TextStyle { line_height: 14.4, ..body(11.5, 400.0) }).color(theme.muted).truncate();
    let pick = offer.pick.clone();
    let go = row()
        .w_full()
        .h(MODEL - 1.0)
        .items_center()
        .gap(11.0)
        .pl(if *inner { 20.0 } else { 10.0 })
        .pr(10.0)
        .radius(12.0)
        .role("option")
        .label(offer.name.to_string())
        .checked(picked)
        // The keyboard stays in the field, and goes down the list with the arrows.
        .tab_index(-1)
        .preserve_focus_on_press(true)
        .on_press(move |app: &mut App, tx: &mut Tx| app.take_model(wants, pick.clone(), tx))
        .child(el().w(20.0).h(20.0).center().child(logo(offer.brand, 20.0, theme)))
        .child(col().grow(1.0).min_w(0.0).pr(26.0).child(name).child(about))
        .child(numbers);
    let go = if hot || picked { go.fill(over()) } else { hovers(go) };
    let star = star(choice, theme).pin(None, Some(0.0), Some(3.0 * COLUMN + 10.0), Some(0.0));
    row().w_full().h(MODEL).items_start().hover_group().child(go).child(star)
}

/// Keeps a model at the top, or lets it go.
fn star(choice: &Choice, theme: &Theme) -> El {
    let gold = oklcha(0.84, 0.13, 85.0, 1.0);
    let Choice { offer, starred, .. } = choice;
    let (pick, turned) = (offer.pick.clone(), !starred);
    let what = if *starred { "Remove from favourites" } else { "Add to favourites" };
    let sign = if *starred { &icons::STARRED } else { &icons::STAR };
    let button = el()
        .w(30.0)
        .h(30.0)
        .center()
        .radius(15.0)
        .label(format!("{} {}", if *starred { "Unstar" } else { "Star" }, offer.name))
        .help(what)
        .preserve_focus_on_press(true)
        .on_press(move |app: &mut App, _: &mut Tx| {
            app.send(Command::Models(Choose::Star { pick: pick.clone(), starred: turned }));
        })
        .child(icon(sign, icons::SMALL, if *starred { gold } else { theme.faint }));
    // In its own heading it goes without saying.
    let quiet = !starred || choice.key.starts_with("favorites ");
    let button = if quiet { button.group_opacity(0.0, 1.0).group_motion(Anim::INSTANT, Anim::INSTANT) } else { button };
    row().items_center().child(button)
}
