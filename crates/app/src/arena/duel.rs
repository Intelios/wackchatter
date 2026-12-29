//! Two replies and the seam between them: a blind round, and a match of a tournament.
//!
//! Until somebody has picked one, there is nothing here that could name a side. The engine hasn't said
//! it yet. Anywhere on a side picks it, and so do 1 and 2. The seam holds the tie and throwing out both.

use std::borrow::Cow;
use std::cell::Cell;
use std::f32::consts::PI;
use std::sync::Arc;
use std::time::Duration;

use rune::text::{RichLayoutOptions, measure_styled};
use rune::{
    Align, AnimExt, Beat, Color, Cursor, Curve, Effect, El, Icon, LiveText, LoopSpec, Sequence, Span, TextStyle,
    Transition, Tx, Vec2, col, el, memo, oklcha, rich, row, text,
};
use wackchatter_engine::arena::{Bout, By, Progress, Reply, Ring};
use wackchatter_engine::{Pieces, Play};
use wackchatter_story::arena::Verdict;
use wackchatter_story::arena::ratings::Move;

use super::{dollars, down, face_of, figure, ghost, many, seconds, up};
use crate::app::{App, timers};
use crate::chat::{After, Setting};
use crate::controls::{QUICK, off, scrolls};
use crate::find::Area;
use crate::icons::{self, icon};
use crate::theme::{GLIDE, SETTLE, Theme, body, display};

/// The seam, and where the page is narrow.
const SEAM: [f32; 2] = [88.0, 70.0];
const NARROW: f32 = 900.0;
/// How large a reply is written, and beside others with their names showing.
pub const PROSE: f32 = 16.0;
pub const SMALLER: f32 = 15.0;
/// How long a rating counts up to what a vote made of it.
const COUNTS: f64 = 0.9;

/// The two ratings that count up once somebody has voted.
pub struct Counting {
    /// Whose they are, and since when.
    of: Option<Arc<str>>,
    since: Option<f64>,
    moves: Option<[Move; 2]>,
    texts: [[LiveText; 2]; 2],
}

impl Default for Counting {
    fn default() -> Self {
        let texts = || [LiveText::new(""), LiveText::new("")];
        Self { of: None, since: None, moves: None, texts: [texts(), texts()] }
    }
}

impl Counting {
    /// Begins when a round has been decided that hadn't been before.
    pub fn follow(&mut self, bout: Option<&Arc<Bout>>, moves: Option<[Move; 2]>, now: f64) {
        let Some((bout, moves)) = bout.zip(moves) else {
            (self.of, self.since, self.moves) = (None, None, None);
            return;
        };
        if self.of.as_ref() != Some(&bout.id) {
            (self.of, self.since, self.moves) = (Some(Arc::clone(&bout.id)), Some(now), Some(moves));
            self.say(0.0);
        }
    }

    /// Has them be where they are going to.
    #[cfg(any(debug_assertions, test))]
    pub fn finish(&mut self) {
        self.since = None;
        self.say(1.0);
    }

    /// Shows them this far on their way.
    fn say(&self, share: f64) {
        let Some(moves) = self.moves else { return };
        for (at, texts) in moves.iter().zip(&self.texts) {
            let whole = f64::from(at.after - at.before);
            let now = (whole * (1.0 - (1.0 - share).powi(3))).round() as i32;
            texts[0].set_instant(format!("{} → {}", at.before, at.before + now));
            texts[1].set_instant(change(now));
        }
    }
}

/// So much more, or less.
pub fn change(by: i32) -> String {
    match by {
        1.. => format!("+{by}"),
        0 => "±0".into(),
        _ => format!("−{}", -by),
    }
}

impl App {
    /// Has the ratings count up.
    pub fn move_arena(&mut self, tx: &mut Tx) {
        let counting = &mut self.arena.room.counting;
        let Some(since) = counting.since else { return };
        let share = (tx.clock() - since) / COUNTS;
        if share >= 1.0 || self.still.get() || !tx.window_visible() {
            counting.since = None;
            counting.say(1.0);
        } else {
            counting.say(share.max(0.0));
            tx.wake_after_key(timers::ARENA, Duration::ZERO);
        }
    }

    /// What comes in some way of its own: the names once a round is decided, a round that is read again,
    /// and what a sitting did.
    pub fn arena_brings(&self) -> [Option<Arc<str>>; 3] {
        let Some(shown) = self.view.arena.as_ref().filter(|_| self.is_in_arena()) else { return [const { None }; 3] };
        let blind = shown.blind.bout.as_ref().filter(|_| shown.blind.verdict.is_some());
        let fight = shown.cups.fight.as_ref().filter(|fight| fight.verdict.is_some()).map(|fight| &fight.bout);
        let round = shown.reads.as_ref().map(|reads| Arc::clone(&reads.round.id));
        let sitting = shown.sitting.as_ref().map(|_| "this sitting".into());
        [fight.or(blind).map(|bout| Arc::clone(&bout.id)), round, sitting]
    }
}

/// What is fought about, and how it stands.
pub struct Duel<'a> {
    pub ring: Ring,
    pub bout: &'a Arc<Bout>,
    pub verdict: Option<Verdict>,
    /// Whether it may still come to nothing.
    pub ties: bool,
    /// What winning is worth, where that is points.
    pub points: Option<u32>,
}

/// How wide a reply gets: 64 of a font's zeros.
pub fn widest(size: f32) -> f32 {
    let zero = measure_styled("0", &[], &[], TextStyle::new(size, 400.0), None, RichLayoutOptions::new()).0;
    64.0 * zero
}

pub fn view(app: &App, duel: &Duel<'_>, room: f32) -> El {
    let theme = &app.look.theme;
    let narrow = room <= NARROW;
    let seam_wide = SEAM[usize::from(narrow)];
    let wide = (room - seam_wide) / 2.0;
    let half = |at: usize| duel.bout.sides.get(at).map(|reply| side(app, duel, reply, at, wide, narrow));
    row()
        .key(format!("duel {}", duel.bout.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_stretch()
        .children(half(0))
        .child(seam(duel, theme).w(seam_wide))
        .children(half(1))
}

fn side(app: &App, duel: &Duel<'_>, reply: &Arc<Reply>, at: usize, wide: f32, narrow: bool) -> El {
    let theme = &app.look.theme;
    let pad = if narrow { [16.0, 14.0] } else { [22.0, 30.0] };
    let pick = [Verdict::Left, Verdict::Right][at];
    let won = duel.verdict == Some(pick);
    let lost = !won && duel.verdict.is_some_and(|verdict| verdict != Verdict::Tie);
    let votes = duel.verdict.is_none() && duel.bout.can_be_judged();
    let letter = ["A", "B"][at];
    let top = match &reply.by {
        Some(by) => wrote(app, duel, by, at, won),
        None => {
            let font = TextStyle { line_height: 30.0, ..display(30.0, 800.0) };
            let letter = text(letter).font(font).color(theme.faint);
            let letter = if votes { letter.group_color(theme.accent) } else { letter };
            row().mb(14.0).child(letter)
        }
    };
    let inner = (wide - 2.0 * pad[1]).min(widest(PROSE));
    let prose = col().w(inner).pb(22.0).child(said(app, &duel.bout.id, at, reply, PROSE, inner));
    let prose = if lost { prose.opacity(0.7) } else { prose };
    let broke = matches!(reply.state, Progress::Failed | Progress::Stopped);
    let again = (broke && duel.verdict.is_none()).then(|| {
        let (ring, bout) = (duel.ring, Arc::clone(&duel.bout.id));
        crate::studio::small(Some(&icons::REFRESH), "Try again", false, theme).key("try again").on_press(
            move |app: &mut App, _: &mut Tx| app.play(Play::Again { ring, bout: Arc::clone(&bout), side: at }),
        )
    });
    let ended =
        ended(reply, theme).map(|words| row().flex_wrap().items_center().gap(10.0).child(words).children(again));
    let page = col()
        .key("page")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pt(pad[0])
        .px(pad[1])
        .child(top)
        .child(prose.children(ended))
        // Whoever presses it means all of it, and not the word under the pointer.
        .selection_enabled(!votes);
    let whole = col()
        .key(letter)
        .w(wide)
        .h_full()
        .radius(20.0)
        .border(1.0, if won { theme.accent_line } else { Color::TRANSPARENT })
        .child(scrolls(page, theme));
    if won {
        return whole.fill(oklcha(0.9, 0.2, 125.0, 0.05));
    }
    if !votes {
        return whole;
    }
    let ring = duel.ring;
    let hint = row()
        .pin(Some(1.0), None, Some(1.0), Some(1.0))
        .items_center()
        .gap(8.0)
        .pt(18.0)
        .px(pad[1])
        .pb(14.0)
        .corners([0.0, 0.0, 19.0, 19.0])
        .linear_gradient(PI, [(0.0, theme.background.alpha(0.0)), (0.45, theme.background), (1.0, theme.background)])
        .group_opacity(0.0, 1.0)
        .group_motion(QUICK, QUICK)
        .inert()
        .child(kbd((at + 1).to_string(), theme))
        .child(text("Click anywhere on this side to pick it").font(body(12.5, 400.0)).color(theme.accent).nowrap());
    whole
        .hover_group()
        .hover_fill(oklcha(0.9, 0.2, 125.0, 0.045))
        .hover_border(theme.accent_line)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label(format!("Pick {letter}"))
        .on_press(move |app: &mut App, _: &mut Tx| app.vote(ring, pick))
        .child(hint)
}

/// Who it was, once that is known: they drop in over what they wrote.
fn wrote(app: &App, duel: &Duel<'_>, by: &By, at: usize, won: bool) -> El {
    let theme = &app.look.theme;
    let name = app.view.arena.as_ref().map_or("", |shown| shown.name(&by.contender)).to_owned();
    let font = TextStyle { tracking: -0.39, line_height: 28.6, ..display(26.0, 750.0) };
    let name = text(name).font(font).color(theme.text).wrap().shrink();
    let name = row().w_full().flex_wrap().items_center().gap(10.0).child(name).children(won.then(|| pick(theme)));
    let points =
        duel.points.filter(|_| won).map(|points| format!(" · +{points} point{}", if points == 1 { "" } else { "s" }));
    let model = format!("{}{}", by.model, points.unwrap_or_default());
    let model = text(model).font(TextStyle { line_height: 18.75, ..body(12.5, 400.0) }).color(theme.faint).truncate();
    let counting = &app.arena.room.counting;
    let counts = counting.moves.filter(|_| counting.of.as_ref() == Some(&duel.bout.id)).map(|moves| {
        let ink = match moves[at].after.cmp(&moves[at].before) {
            std::cmp::Ordering::Greater => up(),
            std::cmp::Ordering::Less => down(),
            std::cmp::Ordering::Equal => theme.text,
        };
        let [rating, by] = &counting.texts[at];
        let one =
            |live: &LiveText, weight, ink| figure(live.get().to_string(), 14.0, weight, ink).live_text_reflow(live);
        row().gap(8.0).child(one(rating, 400.0, theme.text)).child(one(by, 500.0, ink))
    });
    let facts = figure(facts(by), 12.0, 400.0, theme.muted);
    let nums = row().flex_wrap().items_baseline().gaps(6.0, 16.0).children(counts).child(facts);
    let comes = Effect { offset: Vec2::new(0.0, -14.0), ..Effect::opacity(0.0) };
    let glide = Curve::tween(0.55, GLIDE).delay(if at == 1 { 0.08 } else { 0.0 });
    col()
        .key("who wrote it")
        .w_full()
        .gap(4.0)
        .mb(16.0)
        .transition(Transition { insertion: comes, ..Transition::none() })
        .transition_motion(glide, glide)
        .child(name)
        .child(model)
        .child(nums)
}

/// How long it is, how long it took, and what it cost.
pub fn facts(by: &By) -> String {
    let words = Some(many(by.words, "word"));
    let all = [words, by.took.map(seconds), by.dollars.map(dollars)];
    all.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// What says that somebody would keep this one.
pub fn pick(theme: &Theme) -> El {
    let font = TextStyle { tracking: 0.84, line_height: 15.75, ..body(10.5, 650.0) };
    let words = text("YOUR PICK").font(font).color(theme.accent_ink).nowrap();
    row().px(8.0).py(2.0).radius(10.0).fill(theme.accent).label_static("Your pick").child(words)
}

/// A reply as far as it has come.
pub fn said(app: &App, bout: &Arc<str>, at: usize, reply: &Reply, size: f32, width: f32) -> El {
    let theme = &app.look.theme;
    let nothing = reply.pieces.iter().all(Vec::is_empty);
    if nothing {
        let writes = reply.state.is_going_on().then(|| writing(app, theme));
        return col().w_full().children(writes);
    }
    let pieces = reply.pieces.iter().enumerate().map(|(n, _)| {
        let mark = reply.marks.get(n).copied().unwrap_or_default();
        let same = (bout, at, mark, reply.pieces.len(), app.look.revision, [size.to_bits(), width.to_bits()]);
        if app.looks_through(Area::Arena) {
            return piece(&reply.pieces, n, size, width, theme);
        }
        memo(format!("{bout} {at} {n}"), same, || piece(&reply.pieces, n, size, width, theme))
    });
    col().w_full().selection_group(true).children(pieces.collect::<Vec<_>>())
}

/// The same for a round that was played before.
pub fn reads(pieces: &Pieces, size: f32, width: f32, theme: &Theme) -> El {
    let pieces = (0..pieces.len()).map(|n| piece(pieces, n, size, width, theme));
    col().w_full().selection_group(true).children(pieces.collect::<Vec<_>>())
}

fn piece(pieces: &Pieces, n: usize, size: f32, width: f32, theme: &Theme) -> El {
    let texts = Cell::new(0);
    let setting = Setting::reply(theme, size, &texts);
    let before = n.checked_sub(1).and_then(|before| pieces[before].last());
    let after = before.map_or(After::Else(0.0), After::Block);
    col().w_full().children(setting.draw(&pieces[n], after, n + 1 == pieces.len(), width))
}

/// Before there is anything of it.
fn writing(app: &App, theme: &Theme) -> El {
    const BREATHES: &[Beat] =
        &[Beat::new(0.0), Beat::new(0.6).opacity(0.25).scale(0.7), Beat::new(1.2).opacity(1.0).scale(1.0)];
    let dot = el().size(8.0, 8.0).radius(4.0).fill(theme.accent);
    let dot = if app.still.get() { dot } else { dot.looping(LoopSpec::sequence(Sequence::new(BREATHES).repeating())) };
    let words = text("Writing…").font(body(14.0, 400.0)).color(theme.faint).nowrap();
    row().key("writing").items_center().gap(10.0).child(dot).child(words)
}

/// Why there is no more of it.
pub fn ended(reply: &Reply, theme: &Theme) -> Option<El> {
    // An error names the model more often than not, so it is only told once somebody has picked.
    let why = reply.by.as_ref().and_then(|by| by.why.as_deref());
    let words = match reply.state {
        Progress::Failed => why.unwrap_or("This reply failed."),
        Progress::Stopped => "Stopped.",
        _ => return None,
    };
    let words = text(words.to_owned()).font(body(13.5, 400.0)).color(down()).wrap().wrap_anywhere();
    Some(crate::chat::selectable(words, theme).key("why it ended").shrink().min_w(0.0))
}

fn seam(duel: &Duel<'_>, theme: &Theme) -> El {
    let clear = theme.accent_line.alpha(0.0);
    let stops = [(0.0, clear), (0.2, theme.accent_line), (0.8, theme.accent_line), (1.0, clear)];
    let line = el().w(1.0).h_frac(0.92).linear_gradient(PI, stops);
    let line = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().child(line).inert();
    let whole = col().h_full().center().gap(10.0).child(line);
    if duel.verdict.is_some() {
        return whole;
    }
    let font = TextStyle { tracking: 1.3, ..display(13.0, 800.0) };
    let versus = text("VS").font(font).color(theme.accent).nowrap();
    let versus = el().py(6.0).fill(theme.background).child(versus);
    let ring = duel.ring;
    let can = duel.bout.can_be_judged();
    let one = |sign: &'static Icon, label: &'static str, key: &'static str, verdict: Verdict| {
        let button = col()
            .key(label)
            .w(74.0)
            .py(10.0)
            .gap(3.0)
            .items_center()
            .radius(16.0)
            .fill(theme.island)
            .border(1.0, theme.line_strong)
            .hover_group()
            .hover_border(theme.accent)
            .hover_motion(QUICK, QUICK)
            .cursor(Cursor::Pointer)
            .label_static(label)
            .on_press(move |app: &mut App, _: &mut Tx| app.vote(ring, verdict))
            .child(icon(sign, icons::SMALL, theme.soft).group_color(theme.text))
            .child(text(label).font(body(12.0, 400.0)).color(theme.soft).group_color(theme.text).nowrap())
            .child(kbd(key, theme));
        // The line behind it would run through the words of one that is faded.
        if can { button } else { el().radius(16.0).fill(theme.background).child(off(button)) }
    };
    let ties = duel
        .ties
        .then(|| [one(&icons::LINES, "Tie", "3", Verdict::Tie), one(&icons::CLOSE, "Both bad", "4", Verdict::Bad)]);
    whole.child(versus).children(ties.into_iter().flatten())
}

/// A key on the keyboard.
pub fn kbd(key: impl Into<Cow<'static, str>>, theme: &Theme) -> El {
    let key: Cow<'static, str> = key.into();
    let words = text(key).font(TextStyle { line_height: 16.5, ..body(11.0, 400.0) }).color(theme.muted).nowrap();
    row().px(6.0).py(1.0).radius(6.0).border(1.0, theme.line_strong).child(words)
}

/// The same on the pill of a page, in what that is written in.
pub fn kbd_on(key: &'static str, theme: &Theme) -> El {
    let ink = theme.accent_ink;
    let words = text(key).font(TextStyle { line_height: 16.5, ..body(11.0, 400.0) }).color(ink).nowrap();
    // Left to itself, ↵ comes from a font that has it tiny.
    let words = words.span_families([(0..key.len(), "Lucida Grande")]);
    row().px(6.0).py(1.0).radius(6.0).border(1.0, ink).opacity(0.6).child(words)
}

/// What keys do here, under the two.
pub fn keys(all: &[(&'static str, &'static str)], theme: &Theme) -> El {
    let one = |(key, words): &(&'static str, &'static str)| {
        let words = text(*words).font(body(12.5, 400.0)).color(theme.faint).nowrap();
        row().items_center().gap(6.0).child(kbd(*key, theme)).child(words)
    };
    row().flex_wrap().items_center().justify_center().gaps(8.0, 18.0).children(all.iter().map(one))
}

/// The row under the two.
pub fn foot(children: impl IntoIterator<Item = El>) -> El {
    row().w_full().min_h(46.0).items_center().justify_center().gap(14.0).children(children)
}

/// The way to stop what is being written.
pub fn stop(theme: &Theme) -> El {
    ghost(Some(&icons::STOP), "Stop", theme)
        .key("stop")
        .child(kbd("Esc", theme))
        .on_press(|app: &mut App, _: &mut Tx| app.play(Play::Stop))
}

/// Who is asked, and what is said to them.
pub fn scene(app: &App, card: &str, about: String, cue: &str) -> El {
    let theme = &app.look.theme;
    row()
        .grow(1.0)
        .min_w(0.0)
        .items_center()
        .gap(14.0)
        .child(face_of(app, card, 40.0))
        .child(line(about, spoken(cue, TextStyle::new(14.5, 400.0), theme.soft, theme).truncate(), theme))
        .help(cue.to_owned())
}

/// Something small, and what it is about under it.
pub fn line(about: String, under: El, theme: &Theme) -> El {
    let small = TextStyle { line_height: 15.5, ..body(11.5, 400.0) };
    let about = text(about).font(small).color(theme.faint).truncate();
    col().grow(1.0).min_w(0.0).child(about).child(under)
}

/// A line with what somebody does in it set apart from what they say.
pub fn spoken(cue: &str, font: TextStyle, ink: Color, theme: &Theme) -> El {
    let (words, does) = apart(cue);
    let spans = does.into_iter().map(|at| Span::new(at.start, at.end).italic().color(theme.muted));
    rich(words, spans.collect())
        .font(TextStyle { line_height: font.size * 1.35, ..font })
        .color(ink)
        .align(Align::Start)
}

/// Takes the stars off what is done, and says where that is.
fn apart(cue: &str) -> (String, Vec<std::ops::Range<usize>>) {
    let (mut words, mut does, mut rest) = (String::with_capacity(cue.len()), Vec::new(), cue);
    while let Some(from) = rest.find('*') {
        let after = &rest[from + 1..];
        let Some(long) = after.find('*').filter(|long| *long > 0) else {
            // Two in a row, or one alone, are only what they are.
            words.push_str(&rest[..=from]);
            rest = after;
            continue;
        };
        words.push_str(&rest[..from]);
        let start = words.len();
        words.push_str(&after[..long]);
        does.push(start..words.len());
        rest = &after[long + 1..];
    }
    words.push_str(rest);
    (words, does)
}

/// What went wrong.
pub fn problem(why: &str, theme: &Theme) -> El {
    let words = text(why.to_owned()).font(body(13.0, 400.0)).color(theme.text).wrap().wrap_anywhere().w_full();
    row().key("problem").w_full().px(14.0).py(10.0).radius(12.0).fill(theme.danger_soft).role("alert").child(words)
}

/// Something that turns up from a little below.
pub fn rises(place: El, long: f32) -> El {
    let comes = Effect { offset: Vec2::new(0.0, 6.0), ..Effect::opacity(0.0) };
    let glide = Curve::tween(long, SETTLE);
    place.transition(Transition { insertion: comes, ..Transition::none() }).transition_motion(glide, glide)
}

#[cfg(test)]
mod tests {
    use super::{apart, change};

    #[test]
    fn what_is_done_stands_apart_from_what_is_said() {
        let of = |cue| {
            let (words, does) = apart(cue);
            let does: Vec<String> = does.into_iter().map(|at| words[at].to_owned()).collect();
            (words, does)
        };
        assert_eq!(of("*I wait.* Well?"), ("I wait. Well?".into(), vec!["I wait.".into()]));
        assert_eq!(of("no 5*3 stars"), ("no 5*3 stars".into(), vec![]));
        assert_eq!(of("**bold*"), ("*bold".into(), vec!["bold".into()]));
    }

    #[test]
    fn a_change_says_which_way() {
        assert_eq!([change(16), change(0), change(-7)], ["+16", "±0", "−7"]);
    }
}
