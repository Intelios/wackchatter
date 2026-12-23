//! The list: every reply as a column of a strip, and the ones around the picked one as rows, all on
//! the same scale.

use std::f32::consts::FRAC_PI_2;
use std::ops::{Range, RangeInclusive};

use rune::{Anim, Color, Cursor, Curve, El, Shadow, Shape, Tx, col, el, memo, oklcha, row, text};
use wackchatter_engine::inspect::{Outcome, Phase, Span, Try, Turn};

use super::times::{middle_and_slowest, scale, seconds, shown};
use super::{filled, ink, label, scrolls, waiting};
use crate::app::App;
use crate::controls::QUICK;
use crate::theme::{SETTLE, Theme, body, mono};

const WIDTH: f32 = 300.0;
/// Room for what a reply is called, and for its time.
const SIDE: f32 = 46.0;
const GAP: f32 = 8.0;
const INSIDE: f32 = 6.0;
/// What is left for a bar, and how tall it is.
const BAR: [f32; 2] = [WIDTH - 2.0 * (SIDE + GAP + INSIDE), 8.0];

/// The strip, and what is left free at its ends.
const STRIP: [f32; 2] = [WIDTH, 64.0];
const ENDS: f32 = 2.0;
/// With more than this many, nothing is left between them.
const APART: usize = 120;

/// `sharp` is how many pixels a point has.
pub fn view(app: &App, turn: &Turn, one: &Try, sharp: f32) -> El {
    let theme = &app.look.theme;
    let turns = &app.inspect.turns;
    let drawn = (app.inspect.version, &one.key, app.look.revision, sharp.to_bits(), app.inspect.pointed);
    memo("replies", drawn, || {
        let picked = turns.iter().position(|other| other.tries.iter().any(|one| one.key == turn.main().key));
        let picked = picked.unwrap_or(turns.len() - 1);
        let around = shown(turns.len(), picked);
        let scale = scale(turns);
        let strip = (turns.len() > 1).then(|| strip(turns, picked, &around, sharp, app));
        let rows = turns[around].iter().rev().flat_map(|turn| {
            let main = turn.main();
            let others = turn.tries.iter().filter(|other| other.key != main.key);
            let others = others.map(|other| line(app, other, tried(other), scale, *other.key == *one.key, true));
            let first = line(app, main, label(turn), scale, *main.key == *one.key, false);
            std::iter::once(first).chain(others).collect::<Vec<_>>()
        });
        let rows = col().key("replies in the list").w(WIDTH + 8.0).pr(8.0).grow(1.0).min_h(0.0).children(rows);
        // Others take their place at once, and don't fade in over them.
        let rows = rows.instant_changes();
        col()
            .w(WIDTH)
            .min_h(0.0)
            .gap(8.0)
            .label_static("Replies")
            .children(strip)
            .child(legend(theme))
            .child(axis(scale, theme))
            .child(scrolls(rows, theme))
    })
}

/// What a try is called under the one that stands for all of them.
fn tried(one: &Try) -> String {
    match one.take {
        Some(take) => format!("swipe {}", take + 1),
        None if one.outcome == Outcome::Live => "new".into(),
        None => "try".into(),
    }
}

/// How dark it is behind bars.
fn under(theme: &Theme, alpha: f32) -> Color {
    // 3.x doesn't make this one greyer for a grey character.
    oklcha(0.5, 0.02, theme.character.hue, alpha)
}

/// Where the columns of the strip are.
#[derive(Clone, Copy)]
struct Columns {
    /// How many replies each of them stands for: more than one in a chat with more replies than there are pixels.
    each: usize,
    count: usize,
    /// How many pixels a point has.
    sharp: f32,
}

impl Columns {
    const WIDE: f32 = STRIP[0] - 2.0 * ENDS;

    fn new(turns: usize, sharp: f32) -> Self {
        let each = turns.div_ceil((Self::WIDE * sharp) as usize);
        Self { each, count: turns.div_ceil(each), sharp }
    }

    /// Where one begins, and how wide it is. It begins at a whole pixel, or there would be a gap here and there.
    fn place(self, n: usize) -> [f32; 2] {
        let left = |n: usize| (n as f32 * Self::WIDE / self.count as f32 * self.sharp).round() / self.sharp;
        let gap = if self.count > APART || n + 1 == self.count { 0.0 } else { 1.0 };
        [ENDS + left(n), left(n + 1) - left(n) - gap]
    }

    fn of(self, n: usize, turns: &[Turn]) -> Range<usize> {
        n * self.each..((n + 1) * self.each).min(turns.len())
    }

    /// The one that a column shows: the slowest of its few.
    fn turn(self, n: usize, turns: &[Turn]) -> &Turn {
        let long = |turn: &&Turn| turn.main().total.unwrap_or(f64::INFINITY);
        let slowest = turns[self.of(n, turns)].iter().max_by(|one, other| long(one).total_cmp(&long(other)));
        slowest.expect("a column has a reply")
    }
}

/// All replies of the chat, one beside the other. The higher, the longer.
fn strip(turns: &[Turn], picked: usize, around: &RangeInclusive<usize>, sharp: f32, app: &App) -> El {
    /// Wide enough for its stripes to be seen.
    const STRIPED: f32 = 2.0;
    let theme = &app.look.theme;
    let columns = Columns::new(turns.len(), sharp);
    let peak = turns.iter().filter_map(|turn| turn.main().total).fold(1.0, f64::max);
    // They are one drawing. There can be hundreds, and an element for each of their parts is a lot to go through in
    // every frame.
    let (mut bars, mut striped) = (Shape::new(), Vec::new());
    for n in 0..columns.count {
        let here = columns.of(n, turns);
        let seen = here.contains(around.start()) || here.contains(around.end()) || around.contains(&here.start);
        let seen = if seen || app.inspect.pointed == Some(n) { 1.0 } else { 0.5 };
        let main = columns.turn(n, turns).main();
        let [left, wide] = columns.place(n);
        // The first part is at the bottom.
        let mut top = STRIP[1];
        for (phase, share) in parts(main, main.total.map_or(1.0, |total| (total / peak).sqrt())) {
            let tall = share * STRIP[1];
            top -= tall;
            if phase == Phase::Waiting && wide > STRIPED {
                striped.push(filled(el().absolute(left, top).w(wide).h(tall), phase, theme).opacity(seen).inert());
            } else {
                let ink = ink(phase, theme);
                bars = bars.rounded_rect([left, top, wide, tall], 0.0, ink.alpha(ink.a * seen));
            }
        }
    }
    let buttons = (0..columns.count).map(|n| {
        let turn = columns.turn(n, turns);
        let what = turn.main().total.map_or("being written".into(), seconds);
        let key = turn.main().key.clone();
        let [left, wide] = columns.place(n);
        let button = el()
            .key(format!("column {n}"))
            .absolute(left, 0.0)
            .w(wide)
            .h(STRIP[1])
            .radius(1.0)
            .cursor(Cursor::Pointer)
            // The rows are quicker to go through.
            .tab_index(-1)
            .label(format!("{}, {what}", label(turn)))
            .help(format!("{} · {what}", label(turn)))
            .on_hover_change(move |app: &mut App, on, _: &mut Tx| {
                let pointed = &mut app.inspect.pointed;
                *pointed = if on { Some(n) } else { pointed.filter(|other| *other != n) };
            })
            .on_press(move |app: &mut App, _: &mut Tx| app.pick(&key));
        let ring = Shadow { spread: 1.0, color: theme.text, ..Shadow::default() };
        if columns.of(n, turns).contains(&picked) { button.box_shadow(ring) } else { button }
    });
    let all = turns.len() as f32;
    let glide = Anim::new(Curve::tween(0.3, SETTLE));
    let frame = el()
        .key("frame")
        .absolute(0.0, 0.0)
        .h_full()
        .animated_width(STRIP[0] * around.clone().count() as f32 / all, glide)
        .offset(STRIP[0] * *around.start() as f32 / all, 0.0)
        .offset_motion(glide)
        .radius(6.0)
        .fill(theme.accent_soft)
        .border(1.0, theme.accent_line)
        .inert();
    let strip = el().w(STRIP[0]).h(STRIP[1]).fill(under(theme, 0.08)).clip_rounded(10.0);
    let bars = el().key("bars").absolute(0.0, 0.0).w(STRIP[0]).h(STRIP[1]).shape(bars).inert();
    let strip = strip.child(bars).children(striped).children(buttons).child(frame);

    let small = |words: String| text(words).font(mono(9.5)).color(theme.faint).nowrap();
    let brief = middle_and_slowest(turns).map(|(middle, slowest)| {
        let number = slowest.number.map(|number| format!(" (#{number})")).unwrap_or_default();
        let longest = slowest.main().total.unwrap_or_default();
        let brief = format!("median {} · slowest {}{number}", seconds(middle), seconds(longest));
        let ends = [label(&turns[0]), brief, label(&turns[turns.len() - 1])];
        row().w_full().justify_between().children(ends.map(small))
    });
    col().gap(8.0).child(strip).children(brief)
}

/// How much of `whole` each part of a reply's time takes.
fn parts(one: &Try, whole: f64) -> Vec<(Phase, f32)> {
    let Some(total) = one.total else { return vec![(Phase::Writing, whole as f32)] };
    let share = |span: Span| (span.phase, if total > 0.0 { (span.long / total * whole) as f32 } else { 0.0 });
    one.phases().into_iter().map(share).collect()
}

fn legend(theme: &Theme) -> El {
    let names = [
        (Phase::Prompt, "Prompt"),
        (Phase::Waiting, "Waiting"),
        (Phase::Thinking, "Thinking"),
        (Phase::Writing, "Writing"),
    ];
    let names = names.map(|(phase, name)| {
        let swatch = filled(el().w(10.0).h(6.0).radius(2.0), phase, theme);
        let swatch = if phase == Phase::Waiting { swatch.border(1.0, waiting(theme)) } else { swatch };
        let name = text(name).font(body(11.0, 400.0)).color(theme.muted).nowrap();
        row().items_center().gap(5.0).child(swatch).child(name)
    });
    row().w_full().gap(12.0).children(names)
}

/// The scale over the rows: its start, its middle and its end.
fn axis(scale: f64, theme: &Theme) -> El {
    let small = |words: String| text(words).font(mono(9.5)).color(theme.faint).nowrap();
    let ends = ["0".into(), seconds(scale / 2.0), seconds(scale)];
    row().w_full().justify_between().pl(58.0).pr(52.0).children(ends.map(small)).a11y_hidden()
}

/// One try as a row. Another try at a reply is smaller, under the one that stands for it.
fn line(app: &App, one: &Try, name: String, scale: f64, current: bool, other: bool) -> El {
    let theme = &app.look.theme;
    let live = one.outcome == Outcome::Live;
    let old = one.trace.is_none() && !live;
    let share = one.total.map(|total| total / scale);
    let over = share.is_some_and(|share| share > 1.0);
    let broken = one.outcome.is_broken_off();
    let time = match one.total {
        _ if one.outcome == Outcome::Failed && one.trace.is_none_or(|trace| trace.writing.is_none()) => "failed".into(),
        Some(total) => seconds(total),
        None => String::new(),
    };
    let color = match () {
        () if broken => theme.danger,
        () if over => theme.accent,
        () if old => theme.faint,
        () => theme.soft,
    };
    let said = format!("{name}, {}", if live { "being written" } else { &time });
    let time = if live { app.inspect.time.get() } else { time.into() };
    let time = text(&*time).font(mono(10.5)).color(color).nowrap();
    let time = if live { time.live_text_reflow(&app.inspect.time) } else { time };

    let bar = el().w(BAR[0]).h(if other { 5.0 } else { BAR[1] }).fill(under(theme, 0.12)).clip_rounded(3.0);
    let bar = match share {
        None => bar.child(el().w_full().h_full().live_shape(&app.inspect.bar)),
        Some(share) => {
            let parts = parts(one, share.min(1.0));
            let parts = parts.into_iter().map(|(phase, share)| filled(el().h_full().w_frac(share), phase, theme));
            // It didn't get to its end.
            let cut = broken.then(|| el().w(2.0).h_full().fill(theme.danger));
            // It carries on past the end of the scale.
            let dark = oklcha(0.12, 0.02, theme.character.hue, 1.0);
            let on = over.then(|| {
                el().pin(None, Some(0.0), Some(0.0), Some(0.0))
                    .w(8.0)
                    .linear_gradient(FRAC_PI_2, [(0.0, dark.alpha(0.0)), (0.8, dark), (1.0, dark)])
            });
            bar.child(row().w_full().h_full().children(parts).children(cut)).children(on)
        }
    };
    let bar = if other { bar.opacity(0.8) } else { bar };
    let name = if other {
        text(name).font(mono(9.5)).color(theme.faint).pl(10.0)
    } else {
        text(name).font(mono(10.5)).color(theme.muted)
    };
    let key = one.key.clone();
    let whole = row()
        .key(format!("try {}", one.key))
        .w(WIDTH)
        .h(if other { 24.0 } else { 30.0 })
        .items_center()
        .gap(GAP)
        .px(INSIDE)
        .radius(9.0)
        .cursor(Cursor::Pointer)
        .label(said)
        .checked(current)
        .on_press(move |app: &mut App, _: &mut Tx| app.pick(&key))
        .child(el().w(SIDE).child(name.nowrap()))
        .child(bar)
        .child(row().w(SIDE).justify_end().child(time));
    let whole = if old { whole.help("From before tracing began: only its total time is known") } else { whole };
    if current {
        whole.fill(theme.accent_soft).border(1.0, theme.accent_line)
    } else {
        whole.hover_fill(theme.hover).hover_motion(QUICK, QUICK)
    }
}

/// The bar of a reply that is being written: stripes that move along while it grows. `share` is how
/// much of the scale it has taken, and without `now` they stand still.
pub fn stripes(shape: Shape, share: f64, now: Option<f64>, theme: &Theme) -> Shape {
    /// A stripe and what is left beside it, across them, and how many points a second they move.
    const EVERY: f32 = 12.0 / 0.866_025_4;
    const SPEED: f64 = 35.0;
    let [widest, tall] = BAR;
    let width = (share.min(1.0) as f32 * widest).max(4.0);
    let shape = shape.rounded_rect([0.0, 0.0, width, tall], 3.0, theme.accent_soft);
    let from = now.map_or(0.0, |now| (now * SPEED).rem_euclid(f64::from(EVERY)) as f32);
    // They lean to the left on their way down.
    let lean = tall * 0.577_350_3;
    let stripes = (-1..=(width / EVERY).ceil() as i32 + 1).map(|n| from + n as f32 * EVERY);
    stripes.fold(shape, |shape, left| {
        let right = left + EVERY / 2.0;
        let stripe = [[left, 0.0], [right, 0.0], [right - lean, tall], [left - lean, tall]];
        let stripe = within(&stripe, width);
        if stripe.len() < 3 { shape } else { shape.fill(stripe, theme.accent) }
    })
}

/// What is left of a shape between 0 and `right`.
fn within(points: &[[f32; 2]], right: f32) -> Vec<[f32; 2]> {
    let cut = |points: &[[f32; 2]], edge: f32, inside: fn(f32, f32) -> bool| {
        let mut kept = Vec::with_capacity(points.len() + 2);
        for (n, to) in points.iter().enumerate() {
            let from = points[(n + points.len() - 1) % points.len()];
            if inside(from[0], edge) != inside(to[0], edge) {
                kept.push([edge, from[1] + (to[1] - from[1]) * (edge - from[0]) / (to[0] - from[0])]);
            }
            if inside(to[0], edge) {
                kept.push(*to);
            }
        }
        kept
    };
    cut(&cut(points, 0.0, |x, edge| x >= edge), right, |x, edge| x <= edge)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stripe_ends_where_the_bar_does() {
        let stripe = [[4.0, 0.0], [10.0, 0.0], [6.0, 8.0], [0.0, 8.0]];
        assert_eq!(within(&stripe, 20.0), stripe);
        let cut = within(&stripe, 5.0);
        assert!(cut.iter().all(|[x, _]| (0.0..=5.0).contains(x)) && cut.len() == 4, "{cut:?}");
        assert_eq!(within(&stripe, -1.0), Vec::<[f32; 2]>::new());
    }
}
