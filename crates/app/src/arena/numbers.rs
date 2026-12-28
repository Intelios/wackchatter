//! What the rounds say, in pictures: ratings over time, who beats whom, who suits which character,
//! whether length wins, how somebody votes, and the biggest upsets. The charts are as 3.3 draws them,
//! as wide as their panel, with everything in them growing along.

use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;

use rune::text::{RichLayoutOptions, measure_styled};
use rune::{Cursor, El, LineJoin, Shape, StrokeStyle, TextStyle, Tx, col, el, memo, oklcha, row, text};
use wackchatter_engine::arena::{Arena as Shown, Board};
use wackchatter_story::arena::ratings::{Line, START};
use wackchatter_story::arena::{Record, Verdict};

use super::board::opens;
use super::{even, face_of, figure, less_up, many, neither, on_color, series, up, verdict_color};
use crate::app::App;
use crate::find::Area;
use crate::theme::{Theme, body, display, mono};

/// Between two panels, and inside one.
const GAP: f32 = 14.0;
const PAD: f32 = 18.0;
/// Below this they stand under each other.
const NARROW: f32 = 844.0;
/// The most points a line has, and the rounds with a mark.
const POINTS: usize = 200;
const MARKS: usize = 120;
/// How many lines stand out until somebody picks.
const LIT: usize = 6;

impl App {
    /// The lines that stand out.
    fn lit_lines(&self, board: &Board) -> Vec<Arc<str>> {
        self.arena.lit.clone().unwrap_or_else(|| board.settled.iter().take(LIT).cloned().collect())
    }

    fn light_rating(&mut self, contender: &Arc<str>) {
        let Some(shown) = self.view.arena.clone() else { return };
        let mut lit = self.lit_lines(&shown.board);
        match lit.iter().position(|other| other == contender) {
            Some(at) => _ = lit.remove(at),
            None => lit.push(Arc::clone(contender)),
        }
        self.arena.lit = Some(lit);
    }
}

pub fn view(app: &App, shown: &Arc<Shown>, width: f32) -> El {
    let theme = &app.look.theme;
    let board = &shown.board;
    let lit = app.lit_lines(board);
    // Everything here comes from these.
    let from = (Arc::as_ptr(board) as usize, Arc::as_ptr(&shown.everybody).cast::<u8>() as usize);
    let same =
        (from, app.look.revision, lit.clone(), width.to_bits(), Arc::as_ptr(&app.view.people).cast::<u8>() as usize);
    let draws = || {
        let half = if width <= NARROW { width } else { (width - GAP) / 2.0 };
        let race = panel("Ratings over time", "Click a name to light its line", width, theme)
            .child(race(app, shown, &lit, width - 2.0 * PAD))
            .child(ticks(shown, width - 2.0 * PAD, theme));
        let small =
            [
                (board.meetings.len() > 1).then(|| {
                    panel("Head to head", "How often the row beat the column", half, theme)
                        .child(meetings(shown, theme))
                }),
                (!board.best.is_empty()).then(|| {
                    panel("Best for each character", "Who wins most on that card", half, theme).child(best(app, shown))
                }),
                (board.lengths.len() > 1).then(|| {
                    panel("Do longer replies win?", "Average reply length against points won", half, theme)
                        .child(lengths(shown, half - 2.0 * PAD, theme))
                }),
                Some(votes(
                    shown,
                    panel("How you vote", "And who you throw out most", half, theme),
                    half - 2.0 * PAD,
                    theme,
                )),
            ];
        let small: Vec<El> = small.into_iter().flatten().collect();
        let small = row().w_full().flex_wrap().items_stretch().gap(GAP).children(small);
        let upsets = (!board.upsets.is_empty()).then(|| {
            let about = "A lower-rated model beating a higher one, rated as they stood then";
            panel("Biggest upsets", about, width, theme).child(upsets(app, shown))
        });
        let font = TextStyle { tracking: -0.22, ..display(22.0, 700.0) };
        let title = text("The numbers").font(font).color(theme.text).nowrap().mt(10.0);
        col().w_full().gap(GAP).child(title.mb(8.0)).child(race).child(small).children(upsets)
    };
    // Whatever is looked through has to be drawn.
    if app.looks_through(Area::Arena) { draws().key("the numbers") } else { memo("the numbers", same, draws) }
}

fn panel(title: &'static str, about: &'static str, width: f32, theme: &Theme) -> El {
    let title = text(title).font(display(16.0, 700.0)).color(theme.text).nowrap();
    let about = text(about).font(body(12.0, 400.0)).color(theme.faint).wrap().shrink();
    col()
        .w(width)
        .gap(12.0)
        .pt(16.0)
        .px(PAD)
        .pb(PAD)
        .radius(20.0)
        .fill(theme.solid)
        .border(1.0, theme.line)
        .child(row().w_full().flex_wrap().items_baseline().gaps(4.0, 10.0).child(title).child(about))
}

/// Where on a chart some words are.
#[derive(Clone, Copy)]
enum Anchor {
    Before,
    Around,
    After,
}

/// Words on a chart, with their middle as high as `y`.
fn label(words: El, [x, y]: [f32; 2], anchor: Anchor) -> El {
    const ROOM: f32 = 400.0;
    const TALL: f32 = 40.0;
    let place = row().w(ROOM).h(TALL).items_center().child(words).inert();
    match anchor {
        Anchor::Before => place.justify_end().absolute(x - ROOM, y - TALL / 2.0),
        Anchor::Around => place.justify_center().absolute(x - ROOM / 2.0, y - TALL / 2.0),
        Anchor::After => place.absolute(x, y - TALL / 2.0),
    }
}

/// Everybody's rating, round by round.
fn race(app: &App, shown: &Shown, lit: &[Arc<str>], wide: f32) -> El {
    const SIZE: [f32; 2] = [760.0, 260.0];
    const LEFT: f32 = 40.0;
    const RIGHT: f32 = SIZE[0] - 140.0;
    const TOP: f32 = 10.0;
    const BOTTOM: f32 = SIZE[1] - 24.0;
    let theme = &app.look.theme;
    let (board, scale) = (&shown.board, wide / SIZE[0]);
    let rounds = &board.replay.rounds;
    let mut lines: Vec<&Line> =
        board.replay.lines.iter().filter(|line| board.settled.contains(&line.contender)).collect();
    let is_lit = |line: &Line| lit.contains(&line.contender);
    // Whatever stands out lies on top.
    lines.sort_by_key(|line| is_lit(line));

    let ratings = lines.iter().flat_map(|line| line.points.iter().map(|point| point.rating));
    let (low, high) = ratings.fold((START, START), |(low, high), rating| (low.min(rating), high.max(rating)));
    let low = (low - 15).div_euclid(50) * 50;
    let high = -(-(high + 15)).div_euclid(50) * 50;
    let y = |rating: i32| (TOP + (1.0 - (rating - low) as f32 / (high - low) as f32) * (BOTTOM - TOP)) * scale;
    let x = |round: usize| (LEFT + round as f32 / rounds.len().max(1) as f32 * (RIGHT - LEFT)) * scale;

    let mut words = Vec::new();
    let axis = |said: String| figure(said, 10.0 * scale, 400.0, theme.faint);
    let mut shape = Shape::new();
    let apart = if high - low > 400 { 100 } else { 50 };
    for rating in (low..=high).step_by(apart) {
        let ends = [[LEFT * scale, y(rating)], [RIGHT * scale, y(rating)]];
        shape = if rating == START {
            let dashes = StrokeStyle::new().with_dash_array([3.0 * scale, 4.0 * scale]).with_join(LineJoin::Round);
            shape.stroke_styled(ends, false, scale, dashes, theme.line_strong)
        } else {
            shape.rect([ends[0][0], ends[0][1] - scale / 2.0, ends[1][0] - ends[0][0], scale], theme.line)
        };
        words.push(label(axis(rating.to_string()), [(LEFT - 8.0) * scale, y(rating)], Anchor::Before));
    }
    for (at, when) in dates(app, shown) {
        words.push(label(axis(when), [x(at + 1), (SIZE[1] - 9.6) * scale], Anchor::Around));
    }
    let step = ((rounds.len() + 1) / POINTS).max(1);
    for line in &lines {
        let last = line.points.len().saturating_sub(1);
        let kept = line.points.iter().enumerate().filter(|(at, _)| at % step == 0 || *at == last);
        let points: Vec<[f32; 2]> = kept.map(|(at, point)| [x(at), y(point.rating)]).collect();
        shape = if is_lit(line) {
            shape.stroke(points, 2.2 * scale, series(shown.colour(&line.contender)))
        } else {
            shape.stroke(points, 1.2 * scale, oklcha(1.0, 0.0, 0.0, 0.12))
        };
    }
    let ends = lines.iter().filter(|line| is_lit(line));
    let mut ends: Vec<(&Arc<str>, f32)> =
        ends.map(|line| (&line.contender, y(line.points.last().map_or(START, |point| point.rating)) / scale)).collect();
    ends.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut above = f32::NEG_INFINITY;
    for (contender, at) in ends {
        above = at.max(above + 14.0);
        let name: String = shown.name(contender).chars().take(22).collect();
        let name = text(name).font(body(11.5 * scale, 400.0)).color(series(shown.colour(contender))).nowrap();
        words.push(label(name, [(RIGHT + 10.0) * scale, above * scale], Anchor::After));
    }
    let chart =
        el().size(wide, SIZE[1] * scale).shape(shape).role("img").label_static("Ratings over time").children(words);

    let one = |contender: &Arc<str>| {
        let on = lit.contains(contender);
        let bar = series(shown.colour(contender));
        let bar = el().size(10.0, 3.0).radius(1.5).fill(if on { bar } else { bar.alpha(0.35) });
        let name = shown.name(contender).to_owned();
        let to = Arc::clone(contender);
        let button = row()
            .key(format!("light {contender}"))
            .h(26.0)
            .items_center()
            .gap(6.0)
            .px(10.0)
            .radius(13.0)
            .cursor(Cursor::Pointer)
            .role("checkbox")
            .checked(on)
            .label(name.clone())
            .on_press(move |app: &mut App, _: &mut Tx| app.light_rating(&to))
            .child(bar)
            .child(text(name).font(body(12.0, 400.0)).color(if on { theme.text } else { theme.faint }).nowrap());
        if on { button.fill(theme.raised) } else { button }
    };
    let legend = row().w_full().flex_wrap().gap(4.0).children(board.settled.iter().map(one));
    col().w_full().child(chart).child(legend)
}

/// Up to four rounds that say when they were, by their places.
fn dates(app: &App, shown: &Shown) -> Vec<(usize, String)> {
    const TWO_DAYS: i64 = 2 * 86_400_000;
    let rounds = &shown.board.replay.rounds;
    if rounds.len() < 2 {
        return Vec::new();
    }
    let last = rounds.len() - 1;
    let short = rounds[last].created - rounds[0].created < TWO_DAYS;
    let mut places = [0.0, 1.0, 2.0, 3.0].map(|part| (part / 3.0 * last as f32).round() as usize).to_vec();
    // A short history would say the same twice in one place.
    places.dedup();
    let dates = app.dates.borrow();
    let say = |at: usize| {
        let created = rounds[at].created;
        Some((at, if short { dates.clock(created) } else { dates.day(created) }?))
    };
    places.into_iter().filter_map(say).collect()
}

/// A mark for each of the last rounds, which opens it.
fn ticks(shown: &Shown, wide: f32, theme: &Theme) -> El {
    const TALL: f32 = 14.0;
    /// How much taller one gets under the pointer.
    const GROWS: f32 = 2.45;
    let rounds = &shown.board.replay.rounds;
    let from = rounds.len().saturating_sub(MARKS);
    let last = &rounds[from..];
    let each = ((wide + 2.0) / last.len().max(1) as f32 - 2.0).max(0.5);
    let left = |n: usize| n as f32 * (each + 2.0);
    let shape = last.iter().enumerate().fold(Shape::new(), |shape, (n, round)| {
        let color = verdict_color(round.verdict, theme);
        shape.rounded_rect([left(n), 0.0, each, TALL], each.min(4.0) / 2.0, color.alpha(0.65))
    });
    let marks = last.iter().enumerate().map(|(n, round)| {
        let number = from + n + 1;
        let mark = el()
            .key(format!("round {number}"))
            .absolute(left(n), -GROWS)
            .size(each, TALL + 2.0 * GROWS)
            .radius(each.min(4.0) / 2.0)
            .hover_fill(verdict_color(round.verdict, theme))
            // They are in the chart's way for whoever goes from button to button.
            .tab_index(-1)
            .help(format!("Round {number}"))
            .label(format!("Open round {number}"));
        opens(mark, round)
    });
    let about = format!(
        "The last {} rounds. Each mark opens its round: both replies, who wrote them, what you picked.",
        last.len()
    );
    col()
        .w_full()
        .gap(6.0)
        .child(el().size(wide, TALL).shape(shape).children(marks))
        .child(text(about).font(body(11.5, 400.0)).color(theme.faint).wrap())
}

/// How often everybody beat everybody else.
fn meetings(shown: &Shown, theme: &Theme) -> El {
    const CELL: [f32; 2] = [34.0, 26.0];
    const HEAD: f32 = 96.0;
    const APART: f32 = 2.0;
    let board = &shown.board;
    let everybody = &board.settled[..board.meetings.len()];
    let font = TextStyle { line_height: 16.0, ..body(11.5, 500.0) };
    let widest =
        everybody.iter().map(|id| measure_styled(shown.name(id), &[], &[], font, None, RichLayoutOptions::new()).0);
    let widest = widest.fold(0.0, f32::max).ceil() + 7.0;
    let above = everybody.iter().map(|id| {
        // They read upwards, from just over their column.
        const LONG: f32 = 92.0;
        let name = text(shown.name(id).to_owned()).font(font).color(theme.muted).truncate().w(LONG).h(16.0);
        let middle = [8.0, HEAD - 4.0 - LONG / 2.0];
        let name = name.absolute(middle[0] - LONG / 2.0, middle[1] - 8.0).rotate(-FRAC_PI_2);
        el().size(CELL[0], HEAD).child(name)
    });
    let above = row().gap(APART).child(el().w(widest)).children(above);
    let lines = everybody.iter().zip(&board.meetings).map(|(one, meetings)| {
        let name = text(shown.name(one).to_owned()).font(font).color(theme.muted).nowrap();
        let cells = everybody.iter().zip(meetings).map(|(other, record)| {
            let cell = el().size(CELL[0], CELL[1]).center().radius(5.0);
            if one == other {
                return cell;
            }
            let Some((share, color)) = beaten(record) else {
                let none = figure("–", 10.5, 500.0, theme.faint);
                return cell.fill(oklcha(1.0, 0.0, 0.0, 0.04)).help("They have not met").child(none);
            };
            let Record { wins, losses, ties, .. } = record;
            cell.fill(color)
                .help(format!("{} against {}: {wins}–{losses}–{ties}", shown.name(one), shown.name(other)))
                .child(figure(share.to_string(), 10.5, 500.0, on_color()))
        });
        let name = row().w(widest).pr(6.0).justify_end().child(name);
        row().items_center().gap(APART).child(name).children(cells.collect::<Vec<_>>())
    });
    let table = col().gap(APART).child(above).children(lines);
    col().w_full().scroll_x().child(table)
}

/// How many times in a hundred, and the colour of that.
fn beaten(record: &Record) -> Option<(i32, rune::Color)> {
    let share = (record.share()? * 100.0).round() as i32;
    let over = (share - 50) as f32;
    Some(if share >= 50 {
        (share, oklcha(0.55 + over / 110.0, 0.04 + over / 330.0, 140.0, 1.0))
    } else {
        (share, oklcha(0.55 - over / 130.0, 0.04 - over / 380.0, 28.0, 1.0))
    })
}

/// Who writes each character best.
fn best(app: &App, shown: &Shown) -> El {
    let theme = &app.look.theme;
    let lines = shown.board.best.iter().take(LIT).filter_map(|best| {
        let (first, record) = best.leaders.first()?;
        let next = best
            .leaders
            .get(1)
            .map(|(next, record)| format!(" · {} next, {}–{}", shown.name(next), record.wins, record.losses));
        let about = format!("on {}{}", app.card_name(&best.card), next.unwrap_or_default());
        let name = text(shown.name(first).to_owned()).font(TextStyle { line_height: 18.9, ..body(13.5, 600.0) });
        let names = col()
            .grow(1.0)
            .min_w(0.0)
            .child(name.color(theme.text).truncate())
            .child(text(about).font(body(12.0, 400.0)).color(theme.faint).truncate());
        let score = col()
            .items_end()
            .child(figure(format!("{}–{}", record.wins, record.losses), 13.0, 400.0, theme.accent))
            .child(figure("won–lost", 11.0, 400.0, theme.faint));
        Some(row().w_full().items_center().gap(12.0).child(face_of(app, &best.card, 38.0)).child(names).child(score))
    });
    col().w_full().gap(10.0).children(lines.collect::<Vec<_>>())
}

/// How long everybody writes, against how much they win.
fn lengths(shown: &Shown, wide: f32, theme: &Theme) -> El {
    const SIZE: [f32; 2] = [520.0, 230.0];
    const LEFT: f32 = 40.0;
    const RIGHT: f32 = SIZE[0] - 70.0;
    const TOP: f32 = 12.0;
    const BOTTOM: f32 = SIZE[1] - 30.0;
    const DOT: f32 = 6.0;
    let scale = wide / SIZE[0];
    let share = |record: &Record| record.share().unwrap_or_default() as f32 * 100.0;
    let all = &shown.board.lengths;
    let words = all.iter().map(|one| one.words);
    let least = words.clone().min().unwrap_or_default() / 50 * 50;
    let most = words.max().unwrap_or_default().div_ceil(50) * 50;
    let shares = all.iter().map(|one| share(&one.record));
    let low = ((shares.clone().fold(f32::INFINITY, f32::min) - 5.0) / 10.0).floor().max(0.0) as i32 * 10;
    let high = (((shares.fold(0.0, f32::max) + 5.0) / 10.0).ceil() as i32 * 10).min(100);
    let across = most.saturating_sub(least).max(1) as f32;
    let up = (high - low).max(1) as f32;
    let x = |words: u32| (LEFT + words.saturating_sub(least) as f32 / across * (RIGHT - LEFT)) * scale;
    let y = |share: f32| (TOP + (1.0 - (share - low as f32) / up) * (BOTTOM - TOP)) * scale;

    let axis = |said: String| text(said).font(mono(10.0 * scale)).color(theme.faint).nowrap();
    let mut shape = Shape::new();
    let mut said = Vec::new();
    for share in (low..=high).step_by(10) {
        let y = y(share as f32);
        shape = shape.rect([LEFT * scale, y - scale / 2.0, (RIGHT - LEFT) * scale, scale], theme.line);
        said.push(label(axis(format!("{share}%")), [(LEFT - 8.0) * scale, y], Anchor::Before));
    }
    let mut under = vec![least, (least + most).div_ceil(2), most];
    under.dedup();
    said.extend(
        under
            .into_iter()
            .map(|words| label(axis(format!("{words} words")), [x(words), (SIZE[1] - 11.6) * scale], Anchor::Around)),
    );
    for one in all {
        let (x, y, dot) = (x(one.words), y(share(&one.record)), DOT * scale);
        shape = shape.rounded_rect([x - dot, y - dot, 2.0 * dot, 2.0 * dot], dot, series(shown.colour(&one.contender)));
        let name = shown.name(&one.contender);
        let first = name.split([' ', '-']).next().unwrap_or(name);
        let first = text(first.to_owned()).font(body(10.5 * scale, 400.0)).color(theme.muted).nowrap();
        said.push(label(first, [x + 9.0 * scale, y], Anchor::After));
        let rounds = many(one.record.played() as usize, "round");
        let about =
            format!("{name}: {} words on average, {}% of points, {rounds}", one.words, share(&one.record).round());
        said.push(el().absolute(x - dot, y - dot).size(2.0 * dot, 2.0 * dot).radius(dot).help(about));
    }
    el().size(wide, SIZE[1] * scale)
        .shape(shape)
        .role("img")
        .label_static("Reply length against points won")
        .children(said)
}

/// Which side somebody picks, and who they want nothing of.
fn votes(shown: &Shown, panel: El, wide: f32, theme: &Theme) -> El {
    let votes = &shown.board.votes;
    let total = votes.each.iter().sum::<usize>().max(1);
    let kinds = Verdict::ALL.into_iter().zip([("A", up()), ("B", less_up()), ("Tie", even()), ("Both bad", neither())]);
    let parts = kinds.zip(votes.each).filter(|(_, count)| *count > 0).map(|((_, (name, color)), count)| {
        let share = count as f32 / total as f32;
        let percent = (share * 100.0).round() as i32;
        let words = format!("{name} {percent}%");
        let fits = measure_styled(&words, &[], &[], mono(10.5), None, RichLayoutOptions::new()).0 + 6.0 <= share * wide;
        let words = fits.then(|| figure(words, 10.5, 400.0, on_color()));
        let part = row().w(share * wide).h_full().center().fill(color).clip_x();
        part.help(format!("{name}: {}", many(count, "round"))).children(words)
    });
    let bar = row().w(wide).h(26.0).clip_rounded(8.0).children(parts.collect::<Vec<_>>());
    let [a, b, ..] = votes.each;
    let leans = (a + b >= 10).then(|| {
        let apart = a.abs_diff(b) as f32 / (a + b) as f32;
        let words = if apart < 0.1 {
            "A and B win about as often as each other: no side bias.".to_owned()
        } else {
            let side = if a > b { "A" } else { "B" };
            format!("You pick {side} more often. Sides are a coin flip, so this leans on position.")
        };
        text(words).font(body(12.5, 400.0)).color(theme.faint).wrap().w_full()
    });
    let mut out = votes.thrown_out.iter().filter(|(_, share)| *share > 0.0).take(5).peekable();
    let out = out.peek().is_some().then(|| {
        let one = |(contender, share): &(Arc<str>, f64)| {
            const LONG: f32 = 120.0;
            let name = text(shown.name(contender).to_owned()).font(body(12.5, 400.0)).color(theme.soft);
            let long = (share * 4.0).min(1.0) as f32 * LONG;
            let bar = el().size(LONG, 6.0).radius(3.0).fill(theme.raised);
            let bar = bar.child(el().size(long, 6.0).radius(3.0).fill(neither()));
            let percent = figure(format!("{}%", (share * 100.0).round()), 11.0, 400.0, theme.muted);
            let name = name.truncate().grow(1.0).min_w(0.0);
            row().w_full().items_center().gap(10.0).child(name).child(bar).child(row().w(40.0).child(percent))
        };
        col().w_full().gap(6.0).child(super::caps("“Both bad” share", theme)).children(out.map(one).collect::<Vec<_>>())
    });
    panel.child(bar).children(leans).children(out)
}

fn upsets(app: &App, shown: &Shown) -> El {
    let theme = &app.look.theme;
    let one = |upset: &wackchatter_story::arena::figures::Upset| {
        let (won, lost) = upset.sides();
        let title = format!("{} beat {}", shown.name(&won.contender), shown.name(&lost.contender));
        let day = app.dates.borrow().day(upset.round.created).unwrap_or_default();
        let about = format!("Round {} · {} · {day}", upset.number, app.card_name(&upset.round.card));
        let names = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(4.0)
            .child(text(title.clone()).font(body(13.0, 600.0)).color(theme.text).truncate())
            .child(text(about).font(body(12.0, 400.0)).color(theme.faint).truncate());
        let card = row()
            .key(format!("upset {}", upset.number))
            .items_center()
            .gap(12.0)
            .px(12.0)
            .py(10.0)
            .radius(12.0)
            .fill(theme.raised)
            .hover_fill(theme.hover)
            .label(title)
            .child(names)
            .child(figure(format!("{} below", upset.gap), 12.0, 400.0, up()));
        opens(card, &upset.round)
    };
    let cards: Vec<El> = shown.board.upsets.iter().map(one).collect();
    el().w_full().auto_fit_columns(240.0).gap(8.0).children(cards)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_wins_more_is_greener() {
        let record = |wins, losses| Record { wins, losses, ..Record::default() };
        assert_eq!(beaten(&record(0, 0)), None);
        let share = |record: Record| beaten(&record).expect("they have met").0;
        assert_eq!([share(record(3, 1)), share(record(1, 3))], [75, 25]);
        let hue = |record: Record| beaten(&record).expect("they have met").1;
        assert_ne!(hue(record(1, 1)), hue(record(1, 3)));
    }
}
