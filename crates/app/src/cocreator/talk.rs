//! What was said, and what came of each thing on the card.

use std::cell::Cell;
use std::sync::Arc;
use std::time::Instant;

use rune::{
    Align, Anim, Cursor, El, GrowthSpec, Icon, ScrollSpec, TextEdit, TextStyle, Tx, VirtualFill, col, el, memo, row,
    text, text_input,
};
use rune_kit::{ScrollBar, ScrollBarStyle};
use wackchatter_engine::Work;
use wackchatter_engine::cocreator::Kind;
use wackchatter_engine::session::{Chip, Drafting, Part, Said, Session, Talk};
use wackchatter_story::markdown;

use super::field::{bare, dots};
use super::{Armed, Ground, find};
use crate::app::App;
use crate::chat::{After, Setting, glimmer, newest, selectable};
use crate::controls::{self, QUICK, disarms, off};
use crate::find::Area;
use crate::icons::{self, icon};
use crate::spelling::spelled;
use crate::theme::{Theme, body, display};

/// What is said, and between two things that are.
pub const PROSE: TextStyle = TextStyle { line_height: 23.25, ..TextStyle::new(15.0, 400.0) };
const LEADING: f32 = 1.55;
const APART: f32 = 26.0;
/// Between them where the buttons of the one above stand, which are mostly out of sight.
const CLOSER: f32 = 2.0;
/// How far the words fade out under the island.
const VEIL: f32 = 26.0;
/// The most of the width that what you say takes, and beside it in its bubble.
const YOURS: f32 = 0.86;
const BUBBLE: [f32; 2] = [15.0, 10.0];
/// The buttons under something that was said.
const TOOL: f32 = 28.0;
/// How far the words fade out at the bottom.
const FADE: f32 = 22.0;

/// What the conversation's page is called.
pub(super) fn page(session: &Session) -> String {
    format!("talk {}", session.id)
}

impl App {
    /// Has something that was said be put another way, where it stands.
    fn reword(&mut self, turn: usize, tx: &mut Tx) {
        let Some(session) = self.session() else { return };
        let said = session.talk.iter().find_map(|talk| match talk {
            Talk::You { turn: at, text, .. } if *at == turn => Some(Arc::clone(text)),
            _ => None,
        });
        let Some(said) = said else { return };
        self.cocreator.rewords = Some((turn, TextEdit::new(&*said)));
        tx.focus_when_shown(REWORDS, false);
    }

    fn send_reworded(&mut self) {
        let Some((turn, edit)) = self.cocreator.rewords.take() else { return };
        let words = edit.text.trim();
        if !words.is_empty() {
            self.work(Work::Reword { turn, text: words.to_owned() });
        }
    }

    /// Shows the end of the conversation, and stays there.
    pub(super) fn to_the_end_of_talk(&self, tx: &mut Tx) {
        if let Some(session) = self.session() {
            tx.scroll_to_bottom_instant(page(session));
        }
    }
}

const REWORDS: &str = "put it another way";

/// The rows there are: everything that was said, and what is on its way after it.
fn rows(session: &Session) -> usize {
    session.talk.len() + usize::from(goes_apart(session))
}

/// Whether what is being written begins a row of its own. Mostly it goes on in the last one.
fn goes_apart(session: &Session) -> bool {
    session.live.is_some() && !matches!(session.talk.last(), Some(Talk::Them(_)))
}

pub fn view(app: &App, session: &Arc<Session>, ground: Ground) -> El {
    let theme = &app.look.theme;
    let (width, above) = (ground.talk, ground.above);
    if session.talk.is_empty() && session.live.is_none() {
        return nothing(session, ground, theme);
    }
    let count = rows(session);
    let list = col()
        .key("said")
        .w(width)
        .selection_group(true)
        .growth(GrowthSpec::default())
        .virtual_rows(count, 60.0, |app: &App, at| name(app, at).into(), build)
        .virtual_row_estimates(|app: &App, at| Some(guess(app, at)))
        .virtual_fill(VirtualFill::Lazy)
        .virtual_overscan(0.5, 0.25);
    let bar = ScrollBarStyle::neutral(true).thumb(theme.line_strong).thumb_hover(theme.faint);
    col()
        .key(page(session))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .mt(above - VEIL)
        .pt(VEIL)
        .pb(APART)
        .scroll(ScrollSpec { stick_bottom: true })
        .child(list)
        .scroll_bar_styled(bar)
        .clip_fade_linear(0.0, VEIL, 0.0, FADE)
}

/// Before anything was said.
fn nothing(session: &Session, ground: Ground, theme: &Theme) -> El {
    let words = match (session.kind, &session.file) {
        (Kind::Preset, _) => "What would you like this preset to do differently?",
        (Kind::Card, Some(_)) => "What would you like to change about them?",
        (Kind::Card, None) => "Describe who you have in mind.",
    };
    let font = TextStyle { line_height: 29.0, tracking: -0.3, ..display(22.0, 650.0) };
    let words = text(words).font(font).color(theme.muted).wrap().align(Align::Center).max_w(ground.talk * 0.8);
    col().w_full().grow(1.0).min_h(0.0).center().pt(ground.above).child(words)
}

/// What a row is called. A reply keeps its name while it is written.
pub(super) fn name(app: &App, at: usize) -> String {
    let Some(session) = app.session() else { return at.to_string() };
    match session.talk.get(at) {
        Some(Talk::You { line, .. }) => format!("you {line}"),
        Some(Talk::Them(said)) => format!("them {}", said.turn),
        Some(Talk::Summed { line, .. }) => format!("summed {line}"),
        None => {
            let turn = session.talk.iter().rev().find_map(|talk| match talk {
                Talk::You { turn, .. } => Some(*turn),
                Talk::Them(said) => Some(said.turn),
                Talk::Summed { .. } => None,
            });
            format!("them {}", turn.unwrap_or_default())
        }
    }
}

/// How tall a row is, about.
fn guess(app: &App, at: usize) -> f32 {
    let width = app.cocreator.width.get().max(200.0);
    let lines = |text: &str, width: f32| {
        text.lines().map(|line| (line.len() as f32 * 7.2 / width).ceil().max(1.0)).sum::<f32>() * PROSE.line_height
    };
    match app.session().and_then(|session| session.talk.get(at)) {
        Some(Talk::You { text, .. }) => lines(text, width * YOURS) + 2.0 * BUBBLE[1] + TOOL + CLOSER,
        Some(Talk::Them(said)) => {
            let parts = said.parts.iter().map(|part| match part {
                Part::Said(text) => lines(text, width) + 10.0,
                _ => 38.0,
            });
            CLOSER + 33.0 + parts.sum::<f32>() + TOOL
        }
        _ => 60.0,
    }
}

/// What a row is drawn from, besides what was said in it.
struct Stance {
    last: bool,
    /// Something is being written, so nothing here can be asked for.
    busy: bool,
    width: f32,
}

fn build(app: &App, at: usize) -> El {
    let Some(session) = app.session() else { return el() };
    let theme = &app.look.theme;
    let state = &app.cocreator;
    let width = state.width.get();
    let stance = Stance { last: at + 1 == rows(session), busy: session.live.is_some(), width };
    let above = match at.checked_sub(1).and_then(|before| session.talk.get(before)) {
        None => 0.0,
        Some(Talk::Summed { .. }) => APART,
        Some(_) if matches!(session.talk.get(at), Some(Talk::Summed { .. })) => 12.0,
        Some(_) => CLOSER,
    };
    let whole = |inside: El| col().w(width).pt(above).child(inside);
    let look = (app.look.revision, width.to_bits(), stance.last, stance.busy, app.find_stamp(Area::Talk));
    match session.talk.get(at) {
        Some(Talk::You { turn, line, text, given, .. }) => {
            if let Some((_, edit)) = state.rewords.as_ref().filter(|(at, _)| at == turn) {
                return whole(rewording(app, edit));
            }
            let armed = state.armed == Some(Armed::Back(*turn));
            let row = memo(format!("you {line}"), (look, armed), || {
                app.marks(Area::Talk, yours(text, given.as_deref(), [*turn, *line], armed, &stance, theme))
            });
            whole(row)
        }
        Some(Talk::Them(said)) => {
            if let Some(live) = session.live.as_ref().filter(|_| stance.last) {
                return whole(app.marks(Area::Talk, theirs(app, said, Some(live), &stance)));
            }
            let unfolded: Vec<bool> =
                (0..said.parts.len()).map(|part| state.unfolded.contains(&(said.line, part))).collect();
            let stamp = (said.line, said.parts.len(), said.undone, said.edits.len(), said.cut, said.take);
            whole(memo(format!("them {}", said.turn), (look, stamp, unfolded), || {
                app.marks(Area::Talk, theirs(app, said, None, &stance))
            }))
        }
        Some(Talk::Summed { line, text }) => {
            let open = state.unfolded.contains(&(*line, 0));
            whole(app.marks(Area::Talk, summed(*line, text, open, theme)))
        }
        None => match &session.live {
            Some(live) => {
                let model = session.model.as_ref().map(|model| &*model.name).unwrap_or_default();
                let coming = coming(app, live, false, width);
                whole(col().w_full().child(head(model, theme)).children(coming))
            }
            None => el(),
        },
    }
}

/// A button under something that was said.
pub fn tool(sign: &'static Icon, label: &'static str, theme: &Theme) -> El {
    el().key(label)
        .size(TOOL, TOOL)
        .center()
        .radius(9.0)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .label_static(label)
        .help(label)
        .child(icon(sign, icons::SMALL, theme.faint).group_color(theme.text))
}

/// One of them that needs a word.
pub fn worded(sign: &'static Icon, label: &'static str, theme: &Theme) -> El {
    row()
        .key(label)
        .h(TOOL)
        .items_center()
        .gap(6.0)
        .px(9.0)
        .radius(9.0)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .label_static(label)
        .child(icon(sign, icons::SMALL, theme.faint).group_color(theme.text))
        .child(text(label).font(body(12.5, 500.0)).color(theme.muted).group_color(theme.text).nowrap())
}

/// The row of buttons, which is only there for whoever is on it, and always under the last.
pub fn tools(last: bool) -> El {
    let tools = row().h(TOOL).items_center().gap(2.0);
    if last { tools } else { tools.group_opacity(0.0, 1.0).group_motion(QUICK, QUICK) }
}

/// Behind what you say. Nobody has a colour of their own here, so it is the page's.
pub fn bubble(theme: &Theme) -> rune::Color {
    theme.character.at(0.27, 0.025, 0.9)
}

/// What you said, on the right.
fn yours(
    words: &Arc<str>,
    given: Option<&str>,
    [turn, line]: [usize; 2],
    armed: bool,
    stance: &Stance,
    theme: &Theme,
) -> El {
    let said = selectable(text(&**words).font(PROSE).color(theme.text).wrap().wrap_anywhere(), theme);
    let said = said.key(find::said(line, 0)).max_w(stance.width * YOURS - 2.0 * BUBBLE[0]);
    let said = el().px(BUBBLE[0]).py(BUBBLE[1]).radius(18.0).fill(bubble(theme)).child(said);
    let unless_busy = |button: El| if stance.busy { off(button) } else { button };
    let edit = tool(&icons::PENCIL, "Say it another way", theme)
        .on_press(move |app: &mut App, tx: &mut Tx| app.reword(turn, tx));
    let back = if armed {
        let words = text("Click again").font(body(12.0, 400.0)).color(theme.danger).nowrap();
        let help = "Takes this and everything after it back, with what it changed";
        row().key("back").h(TOOL).items_center().px(9.0).radius(9.0).fill(theme.danger_soft).child(words).help(help)
    } else {
        tool(&icons::RESTORE, "Go back to before this", theme).key("back")
    };
    let back = back.cursor(Cursor::Pointer).on_press(move |app: &mut App, _: &mut Tx| {
        if app.cocreator.armed == Some(Armed::Back(turn)) {
            app.disarm_creation();
            app.work(Work::Back(turn));
        } else {
            app.cocreator.armed = Some(Armed::Back(turn));
        }
    });
    let back = disarms(back, App::disarm_creation);
    let copied = Arc::clone(words);
    let copy = tool(&icons::COPY, "Copy", theme);
    let copy = copy.on_press(move |app: &mut App, tx: &mut Tx| app.copy(&copied, tx));
    let ask = (stance.last && !stance.busy).then(|| {
        worded(&icons::SPARKLES, "Get a reply", theme).on_press(|app: &mut App, tx: &mut Tx| {
            app.to_the_end_of_talk(tx);
            app.work(Work::Answer);
        })
    });
    let tools = tools(stance.last && !stance.busy).children(ask).child(unless_busy(edit)).child(copy);
    let tools = tools.child(unless_busy(back)).mt(3.0);
    // What came along from the bench is only named. It can be read there.
    let along = given.map(|who| {
        let words = text(format!("With {who}’s reply from the bench")).font(body(12.5, 400.0)).color(theme.faint);
        let sign = icon(&icons::PLAY, 12.0, theme.faint);
        row().items_center().gap(6.0).mt(6.0).child(sign).child(words.truncate().shrink().min_w(0.0))
    });
    col().w_full().items_end().hover_group().child(said).children(along).child(tools)
}

/// The same while somebody puts it another way.
fn rewording(app: &App, edit: &TextEdit) -> El {
    let theme = &app.look.theme;
    let field = text_input(edit, PROSE)
        .key(REWORDS)
        .w_full()
        .min_w(0.0)
        .px(BUBBLE[0])
        .py(BUBBLE[1])
        .radius(18.0)
        .fill(bubble(theme))
        .border(1.0, theme.accent_line)
        .color(theme.text)
        .caret(theme.accent, theme.selection)
        .wrap_anywhere()
        .no_focus_ring()
        .label_static("What you said")
        .on_submit(|app: &mut App, tx: &mut Tx| {
            app.to_the_end_of_talk(tx);
            app.send_reworded();
        })
        .on_escape(|app: &mut App, _: &mut Tx| app.cocreator.rewords = None);
    let field =
        spelled(field, app, REWORDS, edit, |app| app.cocreator.rewords.as_mut().map(|(_, edit)| edit), |_, _| {});
    let note = controls::hint("What came after it is taken back.", theme);
    let cancel = controls::ghost("Cancel", theme).on_press(|app: &mut App, _: &mut Tx| app.cocreator.rewords = None);
    let send = controls::solid("Send", theme.accent, theme.accent_ink).on_press(|app: &mut App, tx: &mut Tx| {
        app.to_the_end_of_talk(tx);
        app.send_reworded();
    });
    let foot = row().w_full().items_center().gap(8.0).mt(8.0).child(note).child(el().grow(1.0));
    col().w_full().child(field).child(foot.child(cancel).child(send))
}

/// Who speaks, and with which model.
fn head(model: &str, theme: &Theme) -> El {
    let sign = el().size(26.0, 26.0).center().radius(13.0).fill(theme.accent_soft);
    let sign = sign.child(icon(&icons::SPARKLES, 14.0, theme.accent));
    let name = text("Co-Creator").font(body(14.0, 600.0)).color(theme.accent).nowrap();
    let model = text(model).font(body(13.0, 400.0)).color(theme.faint).truncate().shrink().min_w(0.0);
    row().w_full().items_center().gap(9.0).mb(7.0).child(sign).child(name).child(model)
}

/// Words the way a message has them.
pub fn prose(words: &str, width: f32, growing: bool, theme: &Theme) -> El {
    let texts = Cell::new(0);
    let mut setting = Setting::card(theme, PROSE.size, LEADING, &texts).even(10.0);
    (setting.growing, setting.color) = (growing, theme.text);
    col().w_full().children(setting.draw(&markdown::read(words), After::Else(0.0), true, width))
}

/// What it said and did, and what is still coming after that.
fn theirs(app: &App, said: &Arc<Said>, live: Option<&Arc<Drafting>>, stance: &Stance) -> El {
    let theme = &app.look.theme;
    let state = &app.cocreator;
    let parts = said.parts.iter().enumerate().map(|(at, part)| match part {
        Part::Thought(thoughts) => {
            let open = state.unfolded.contains(&(said.line, at));
            thought(thoughts, (said.line, at), open, stance.width, theme)
        }
        Part::Said(words) => prose(words, stance.width, false, theme).key(find::said(said.line, at)),
        Part::Did(chips) => did(chips, theme),
        Part::Test(test) => super::bench::proposed(app, test, theme),
    });
    let whole = col()
        .w_full()
        .gap(10.0)
        .children(parts)
        .children(live.map(|live| col().w_full().gap(10.0).children(coming(app, live, true, stance.width))));
    let whole = col().w_full().hover_group().child(head(&said.model.1, theme)).child(whole);
    if live.is_some() {
        return whole;
    }
    let left = said.edits.len() - said.undone;
    let all = (!said.edits.is_empty() && !stance.busy).then(|| {
        let edits = said.edits.clone();
        let (sign, label, work): (_, _, fn(Vec<u32>) -> Work) = match left {
            0 => (
                &icons::REDO,
                if said.edits.len() == 1 { "Put it back" } else { "Put them back" }.into(),
                Work::PutBack,
            ),
            1 => (&icons::UNDO, "Undo".into(), Work::TakeBack),
            left => (&icons::UNDO, format!("Undo all {left}"), Work::TakeBack),
        };
        let button = bare(sign, label, theme).key("undo all").h(TOOL).px(7.0).mr(4.0);
        button.on_press(move |app: &mut App, _: &mut Tx| app.redraft(work(edits.clone())))
    });
    whole.child(under(said, all, stance, theme))
}

/// What can be asked for about a reply. The first of it is to have nothing of what it did.
fn under(said: &Arc<Said>, undo: Option<El>, stance: &Stance, theme: &Theme) -> El {
    let (shown, of) = said.take;
    let takes = (of > 1).then(|| {
        let step = |sign, label, to: Option<usize>| {
            let button = tool(sign, label, theme).w(22.0);
            match to.filter(|_| !stance.busy && stance.last) {
                Some(to) => button.on_press(move |app: &mut App, _: &mut Tx| app.redraft(Work::Take(to))),
                None => off(button),
            }
        };
        let count = text(format!("{}/{of}", shown + 1)).font(body(12.0, 400.0)).color(theme.faint).nowrap();
        row()
            .items_center()
            .mr(4.0)
            .child(step(&icons::CHEVRON_LEFT, "The take before", shown.checked_sub(1)))
            .child(count)
            .child(step(&icons::CHEVRON_RIGHT, "The next take", (shown + 1 < of).then_some(shown + 1)))
    });
    let unless_busy = |button: El| if stance.busy { off(button) } else { button };
    let again = stance.last.then(|| {
        unless_busy(tool(&icons::REFRESH, "Another take", theme).on_press(|app: &mut App, tx: &mut Tx| {
            app.to_the_end_of_talk(tx);
            app.work(Work::Again);
        }))
    });
    let copied = Arc::clone(said);
    let copy = (!said.text().is_empty()).then(|| {
        tool(&icons::COPY, "Copy", theme).on_press(move |app: &mut App, tx: &mut Tx| app.copy(&copied.text(), tx))
    });
    let cut = said.cut.then(|| text("Stopped early").font(body(12.0, 400.0)).color(theme.accent).nowrap().ml(6.0));
    let on = (said.cut && stance.last && !stance.busy).then(|| {
        worded(&icons::FORWARD, "Continue", theme).on_press(|app: &mut App, tx: &mut Tx| {
            app.to_the_end_of_talk(tx);
            app.work(Work::GoOn);
        })
    });
    let tools = tools((stance.last && !stance.busy) || said.cut).ml(-7.0).mt(6.0);
    tools.children(undo).children(takes).children(again).children(copy).children(on).children(cut)
}

/// What it changed, each to be shown on the card.
fn did(chips: &[Chip], theme: &Theme) -> El {
    let chips = chips.iter().map(|chip| {
        let words = text(&*chip.label).font(body(13.0, 500.0)).truncate().shrink().min_w(0.0);
        let place = Arc::clone(&chip.place);
        let look = row()
            .key(format!("did {}", chip.edit))
            .h(26.0)
            .max_w(260.0)
            .items_center()
            .px(10.0)
            .radius(13.0)
            .cursor(Cursor::Pointer)
            .hover_motion(QUICK, QUICK)
            .preserve_focus_on_press(true)
            .on_press(move |app: &mut App, tx: &mut Tx| app.show_place(&place, tx));
        if chip.undone {
            let words = words.color(theme.faint).strike(0, chip.label.len(), Some(theme.faint));
            look.border(1.0, theme.line).label(format!("{}, undone", chip.label)).child(words)
        } else {
            let words = words.color(theme.accent);
            let look = look.fill(theme.character.at(0.77, 0.15, 0.13)).hover_fill(theme.character.at(0.77, 0.15, 0.22));
            look.label(format!("Changed: {}", chip.label)).child(words)
        }
    });
    row().w_full().flex_wrap().gap(6.0).children(chips)
}

/// What it thought before it said something, folded away.
fn thought(thoughts: &str, at: (usize, usize), open: bool, width: f32, theme: &Theme) -> El {
    let label = body(12.5, 600.0);
    let fold = row()
        .w_fit()
        .items_center()
        .gap(7.0)
        .hover_group()
        .cursor(Cursor::Pointer)
        .label_static("Its thoughts")
        .expanded(open)
        .on_press(move |app: &mut App, _: &mut Tx| {
            if !app.cocreator.unfolded.remove(&at) {
                app.cocreator.unfolded.insert(at);
            }
        })
        .child(icon(&icons::SPARK, icons::SMALL, theme.faint).group_color(theme.soft))
        .child(text("Thoughts").font(label).color(theme.faint).group_color(theme.soft).nowrap())
        .child(controls::chevron(open, theme.faint));
    let inside = open.then(|| {
        let texts = Cell::new(0);
        let mut setting = Setting::card(theme, 13.0, 1.55, &texts).even(8.0);
        setting.color = theme.muted;
        let words = setting.draw(&markdown::read(thoughts), After::Else(0.0), true, width - 16.0);
        col().w_full().mt(6.0).pl(14.0).border_sides([0.0, 0.0, 0.0, 2.0], theme.accent_line).children(words)
    });
    col().w_full().child(fold).children(inside)
}

/// What is on its way: its thoughts, its words, and what it works on. `goes_on` is that there is some of
/// it already.
pub fn coming(app: &App, live: &Drafting, goes_on: bool, width: f32) -> Vec<El> {
    let theme = &app.look.theme;
    let still = app.still.get();
    let label = body(12.5, 600.0);
    let mut parts = Vec::new();
    let thinks = !live.thoughts.trim().is_empty();
    if thinks && live.text.is_empty() && live.writing.is_none() {
        let sign = icon(&icons::SPARK, icons::SMALL, theme.faint);
        let line = row().items_center().gap(7.0).child(sign).child(glimmer("Thinking", label, theme));
        let words = newest(&live.thoughts).to_owned();
        let words = text(words).font(TextStyle { line_height: 20.0, ..body(13.0, 400.0) }).color(theme.faint);
        let words = words.wrap().wrap_anywhere().w_full();
        let window = col().w_full().max_h(62.0).pt(4.0).justify_end().clip_y().mask_fade_y(0.45, 0.0).child(words);
        parts.push(col().key("thinking").w_full().child(line).child(window).instant_changes());
    }
    if !live.text.is_empty() {
        parts.push(prose(&live.text, width, true, theme).key("its words"));
    }
    let does = match (&live.writing, &live.again) {
        _ if live.folding => Some("Summing up what was said so far".to_owned()),
        (_, Some(again)) => {
            let left = again.at.saturating_duration_since(Instant::now()).as_secs_f64().ceil();
            Some(if left > 0.0 { format!("Trying again in {left} s") } else { "Trying again".into() })
        }
        (Some(writing), _) => Some(match &writing.label {
            Some(label) => format!("Writing {}", in_a_sentence(label)),
            None => "Working on it".into(),
        }),
        (None, None) if live.text.is_empty() && !thinks => {
            Some(if goes_on { "Looking at what comes next" } else { "Reading what you said" }.into())
        }
        (None, None) => None,
    };
    let why = live.again.as_ref().map(|again| controls::hint(&*again.why, theme));
    parts.extend(does.map(|does| {
        let words = text(does).font(body(13.5, 500.0)).color(theme.accent).nowrap();
        row().key("does").items_center().gap(9.0).child(dots(still, theme.accent)).child(words)
    }));
    parts.extend(why);
    parts
}

/// A field in the middle of a sentence: “Writing the first message”.
fn in_a_sentence(label: &str) -> String {
    let field = wackchatter_engine::session::FIELDS.iter().any(|(_, name)| *name == label);
    if field && label == "Tags" {
        return "the tags".into();
    }
    if field {
        return format!("the {}", label.to_lowercase());
    }
    // Everything else has a name of its own.
    label.to_owned()
}

/// A summary took the place of what stands above it.
fn summed(line: usize, words: &str, open: bool, theme: &Theme) -> El {
    let rule = || el().grow(1.0).h(1.0).fill(theme.line);
    let label = text("The model knows what is above from a summary").font(body(12.0, 400.0));
    let label = label.color(theme.faint).group_color(theme.soft).nowrap();
    let fold = row()
        .items_center()
        .gap(6.0)
        .hover_group()
        .cursor(Cursor::Pointer)
        .label_static("Its summary")
        .expanded(open)
        .on_press(move |app: &mut App, _: &mut Tx| {
            if !app.cocreator.unfolded.remove(&(line, 0)) {
                app.cocreator.unfolded.insert((line, 0));
            }
        })
        .child(label)
        .child(controls::chevron(open, theme.faint));
    let head = row().w_full().items_center().gap(12.0).child(rule()).child(fold).child(rule());
    let inside = open.then(|| {
        let words = text(words).font(TextStyle { line_height: 20.0, ..body(13.0, 400.0) }).color(theme.muted);
        selectable(words.wrap().wrap_anywhere().w_full().mt(10.0), theme).key(find::said(line, 0))
    });
    col().w_full().child(head).children(inside)
}
