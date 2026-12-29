//! The leaderboard: how everybody stands, how sure that is, what the last sitting did, and any round
//! again. Everything on it is worked out from the rounds, of one character alone once somebody picks
//! their face.

use std::sync::Arc;

use rune::{Anim, Color, Cursor, El, Shape, Span, TextStyle, Tx, col, el, oklcha, rich, row, text};
use wackchatter_engine::Play;
use wackchatter_engine::arena::{Arena as Shown, Line, Reread, Sitting};
use wackchatter_story::arena::ratings::START;
use wackchatter_story::arena::{Mark, Round, Side, Verdict};

use super::duel::{self, rises};
use super::{Screen, dollars, dot, down, face_of, figure, many, mark_color, pill, seconds, span, thousands, up};
use crate::app::App;
use crate::controls::{QUICK, scrolls};
use crate::icons::{self, icon};
use crate::inspect::within;
use crate::studio::small;
use crate::theme::{Theme, body, display};

/// How wide it gets, and what is beside it.
const WIDEST: f32 = 1280.0;
pub const SIDE: f32 = 28.0;
/// Between one part of it and the next.
const APART: f32 = 22.0;
/// The columns that are as wide as what is in them, and the room between two and at the ends.
const COLUMNS: [f32; 6] = [34.0, 110.0, 64.0, 92.0, 86.0, 58.0];
const GAP: f32 = 14.0;
/// The least the name and the band take.
const LEAST: [f32; 2] = [170.0, 180.0];
const ROW: f32 = 52.0;
/// Where a round is read again.
const SHEET: &str = "a round again";
const PAGE: &str = "leaderboard";

impl App {
    /// Shows a round as it was, and goes to where it is.
    pub fn open_round(&mut self, round: &Arc<str>, tx: &mut Tx) {
        self.arena.opened = Some(Arc::clone(round));
        self.play(Play::Reread(Some(Arc::clone(round))));
        self.follow_round(tx);
    }

    /// Goes there once it can be seen.
    pub fn follow_round(&mut self, tx: &mut Tx) {
        let reads = self.view.arena.as_ref().and_then(|shown| shown.reads.as_ref());
        if self.arena.opened.is_some() && reads.map(|reads| &reads.round.id) == self.arena.opened.as_ref() {
            self.arena.opened = None;
            tx.scroll_into_view_in(PAGE, SHEET);
        }
    }

    fn play_blind(&mut self) {
        self.show_names(false);
        self.show_arena(Screen::Bench);
    }
}

pub fn view(app: &App, shown: &Arc<Shown>) -> El {
    let theme = &app.look.theme;
    let board = &shown.board;
    let room = app.margin.room(app.window.get()).1;
    let width = room.min(WIDEST) - 2.0 * SIDE;
    let sitting = shown.sitting.as_ref().filter(|_| board.only.is_none() && !app.arena.hides_sitting);
    let table = if board.lines.is_empty() {
        let words = "No blind rounds yet. Add two models to the pool on the island, then play a round.";
        let words = text(words).font(body(15.0, 400.0)).color(theme.muted).wrap().align(rune::Align::Center);
        col().w_full().items_center().px(20.0).py(40.0).radius(20.0).fill(theme.solid).child(words)
    } else {
        table(shown, width, theme)
    };
    let numbers = (!board.replay.rounds.is_empty()).then(|| super::numbers::view(app, shown, width));
    let page = col()
        .w(width)
        .gap(APART)
        .pt(8.0)
        .pb(48.0)
        .child(head(app, shown))
        .children(sitting.map(|sitting| band(app, shown, sitting, theme)))
        .children(shown.reads.as_ref().map(|reads| sheet(app, shown, reads, width)))
        .child(table.key("standings"))
        .children(twins(shown, theme))
        .children(merges(shown, theme))
        .children(numbers);
    let page = col().key(PAGE).w_full().h_full().items_center().child(page).scroll_margin(8.0);
    scrolls(page, theme)
}

/// The name of a page.
pub fn title(words: &'static str, theme: &Theme) -> El {
    let font = TextStyle { tracking: -1.0, line_height: 40.0, ..display(40.0, 750.0) };
    text(words).font(font).color(theme.text).nowrap()
}

fn head(app: &App, shown: &Shown) -> El {
    let theme = &app.look.theme;
    let board = &shown.board;
    let rounds = &board.replay.rounds;
    let since = rounds.first().and_then(|round| app.dates.borrow().day(round.created));
    let about = [
        Some(many(rounds.len(), "blind round")),
        Some(many(board.lines.len(), "model")),
        since.map(|day| format!("since {day}")),
        board.only.as_ref().map(|card| format!("only {}", app.card_name(card))),
    ];
    let about: Vec<String> = about.into_iter().flatten().collect();
    let words =
        col().gap(8.0).child(title("Leaderboard", theme)).child(figure(about.join(" · "), 12.0, 350.0, theme.muted));
    let faces = (board.faces.len() > 1).then(|| {
        let all = board.only.is_none();
        let every = row()
            .key("every character")
            .h(30.0)
            .items_center()
            .px(11.0)
            .radius(15.0)
            .fill(if all { theme.raised } else { Color::TRANSPARENT })
            .hover_group()
            .cursor(Cursor::Pointer)
            .role("radio")
            .checked(all)
            .label_static("Every character")
            .on_press(|app: &mut App, _: &mut Tx| app.play(Play::Only(None)))
            .child(
                text("Every character")
                    .font(body(12.5, 400.0))
                    .color(if all { theme.text } else { theme.muted })
                    .group_color(theme.text)
                    .nowrap(),
            );
        let one = |card: &Arc<str>| {
            const ACROSS: f32 = 32.0;
            let on = board.only.as_ref() == Some(card);
            let to = Arc::clone(card);
            let face = el()
                .key(format!("only {card}"))
                .size(ACROSS, ACROSS)
                .radius(ACROSS / 2.0)
                .hover_group()
                .cursor(Cursor::Pointer)
                .role("radio")
                .checked(on)
                .label(format!("Only rounds on {}", app.card_name(card)))
                .help(format!("Only rounds on {}", app.card_name(card)))
                .on_press(move |app: &mut App, _: &mut Tx| {
                    app.play(Play::Only((!on).then(|| Arc::clone(&to))));
                });
            let picture = face_of(app, card, ACROSS);
            if on {
                let ring = |spread, color| rune::Shadow { spread, color, ..rune::Shadow::default() };
                face.box_shadow(ring(2.0, theme.background)).box_shadow(ring(4.0, theme.accent)).child(picture)
            } else {
                face.child(picture.group_opacity(0.55, 0.9).group_motion(QUICK, QUICK))
            }
        };
        let faces = board.faces.iter().take(8).map(one);
        row().role("radiogroup").label_static("Only one character").items_center().gap(6.0).child(every).children(faces)
    });
    let play = pill(Some(&icons::FORWARD), "Play a round", 46.0, theme)
        .key("play a round")
        .on_press(|app: &mut App, _: &mut Tx| app.play_blind());
    row()
        .w_full()
        .flex_wrap()
        .items_end()
        .gaps(14.0, 18.0)
        .pt(8.0)
        .child(words)
        .child(el().grow(1.0))
        .children(faces)
        .child(play)
}

/// What the rounds somebody is in the middle of did.
fn band(app: &App, shown: &Shown, sitting: &Sitting, theme: &Theme) -> El {
    let lately = &sitting.lately;
    let count = lately.sitting.to - lately.sitting.from;
    let number = TextStyle { line_height: 32.0, ..display(32.0, 750.0) };
    let small = TextStyle { tracking: 0.77, line_height: 16.5, ..body(11.0, 500.0) };
    let of = if count == 1 { "ROUND THIS SITTING" } else { "ROUNDS THIS SITTING" };
    let first = col()
        .gap(4.0)
        .child(text(count.to_string()).font(number).color(theme.accent).nowrap())
        .child(text(of).font(small).color(theme.muted).nowrap());
    let mut moved: Vec<_> = lately.everybody.iter().filter(|sat| sat.change != 0).collect();
    moved.sort_by_key(|sat| std::cmp::Reverse(sat.change));
    let moves = moved.into_iter().map(|sat| {
        let ink = if sat.change > 0 { up() } else { down() };
        let name = text(shown.name(&sat.contender).to_owned()).font(body(13.0, 400.0)).color(theme.soft).nowrap();
        row().items_baseline().gap(5.0).child(name).child(figure(duel::change(sat.change), 12.0, 500.0, ink))
    });
    let upset = lately.upset.as_ref().map(|upset| {
        let (won, lost) = upset.sides();
        let (won, lost) = (shown.name(&won.contender), shown.name(&lost.contender));
        let words = format!("Biggest upset: {won} over {lost} on {}", app.card_name(&upset.round.card));
        let line = el().w_full().h(1.0).fill(theme.text).group_opacity(0.0, 1.0);
        let line = line.group_motion(Anim::INSTANT, Anim::INSTANT).pin(Some(0.0), None, Some(0.0), Some(1.0));
        let round = Arc::clone(&upset.round.id);
        col()
            .key("biggest upset")
            .hover_group()
            .cursor(Cursor::Pointer)
            .label(words.clone())
            .on_press(move |app: &mut App, tx: &mut Tx| app.open_round(&round, tx))
            .child(text(words).font(body(13.0, 400.0)).color(theme.muted).group_color(theme.text).truncate())
            .child(line)
    });
    let long = lately.sitting.end - lately.sitting.start;
    let long = if long > 0 { span(long) } else { "Just now".into() };
    let spend = sitting.spend;
    let spent = spend.priced.then(|| {
        let more = if spend.complete { "" } else { "+" };
        format!("{}{more} · {} tokens", dollars(spend.dollars), thousands(spend.tokens))
    });
    let last = [Some(long), spent].into_iter().flatten().map(|words| figure(words, 12.0, 400.0, theme.muted));
    let last = col().items_end().gap(1.0).children(last);
    let close = super::room::icon_button(&icons::CLOSE, "Hide this sitting", theme)
        .size(26.0, 26.0)
        .pin(None, Some(10.0), Some(10.0), None)
        .on_press(|app: &mut App, _: &mut Tx| app.arena.hides_sitting = true);
    let across = std::f32::consts::FRAC_PI_2;
    let band = row()
        .key("this sitting")
        .w_full()
        .items_center()
        .gap(20.0)
        .py(14.0)
        .pl(18.0)
        .pr(44.0)
        .radius(18.0)
        .linear_gradient(across, [(0.0, theme.accent_soft), (0.75, theme.accent_soft.alpha(0.0))])
        .border(1.0, theme.accent_line)
        .child(first)
        .child(row().grow(1.0).min_w(0.0).flex_wrap().gaps(6.0, 16.0).children(moves).children(upset))
        .child(last)
        .child(close);
    rises(band, 0.4)
}

/// A round as it was: both replies, and who wrote them.
fn sheet(app: &App, shown: &Shown, reads: &Arc<Reread>, width: f32) -> El {
    let theme = &app.look.theme;
    let round = &reads.round;
    let number = shown.board.number(&round.id).unwrap_or(0);
    let who = format!("Round {number} · {}", app.card_name(&round.card));
    let when = {
        let dates = app.dates.borrow();
        [dates.day(round.created), dates.clock(round.created)].into_iter().flatten().collect::<Vec<_>>().join(", ")
    };
    let said = match round.verdict {
        Verdict::Tie => " · You called it a tie",
        Verdict::Bad => " · You threw both out",
        Verdict::Left | Verdict::Right => "",
    };
    let small = body(12.0, 400.0);
    let names = col()
        .grow(1.0)
        .min_w(0.0)
        .child(text(who).font(display(17.0, 700.0)).color(theme.text).truncate())
        .child(text(format!("{when}{said}")).font(small).color(theme.faint).truncate());
    let close = small_close(theme);
    let head = row().w_full().items_center().gap(12.0).child(face_of(app, &round.card, 40.0)).child(names).child(close);
    let cue = (!reads.cue.is_empty()).then(|| {
        let cue = rich(reads.cue.to_string(), vec![Span::new(0, reads.cue.len()).italic()])
            .font(body(13.5, 400.0))
            .color(theme.muted);
        cue.wrap().wrap_anywhere().w_full()
    });
    const PAD: f32 = 20.0;
    let wide = (width - 2.0 * PAD - GAP) / 2.0;
    let sides = round.sides().into_iter().zip(&reads.sides).enumerate().map(|(at, (side, pieces))| {
        let won = round.verdict == [Verdict::Left, Verdict::Right][at];
        let inner = wide - 32.0;
        let page = col()
            .key("page")
            .w_full()
            .max_h(460.0)
            .px(16.0)
            .py(14.0)
            .child(wrote(shown, side, won, theme))
            .child(duel::reads(pieces, duel::PROSE, inner.min(duel::widest(duel::PROSE)), theme));
        col()
            .key(["left", "right"][at])
            .w(wide)
            .radius(16.0)
            .fill(theme.raised)
            .border(1.0, if won { theme.accent_line } else { Color::TRANSPARENT })
            .child(scrolls(page, theme))
    });
    let sheet = col()
        .key(SHEET)
        .w_full()
        .gap(14.0)
        .px(PAD)
        .py(18.0)
        .radius(20.0)
        .fill(theme.solid)
        .border(1.0, theme.accent_line)
        .child(head)
        .children(cue)
        .child(row().w_full().items_stretch().gap(GAP).children(sides.collect::<Vec<_>>()));
    rises(sheet, 0.3)
}

fn small_close(theme: &Theme) -> El {
    small(None, "Close", false, theme)
        .key("close the round")
        .on_press(|app: &mut App, _: &mut Tx| app.play(Play::Reread(None)))
}

fn wrote(shown: &Shown, side: &Side, won: bool, theme: &Theme) -> El {
    let words = side.text.split_whitespace().count();
    let took = side.usage.as_ref().and_then(|usage| usage.took).map(std::time::Duration::from_millis);
    let facts = [Some(many(words, "word")), took.map(seconds)];
    let facts = facts.into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let name = text(shown.name(&side.contender).to_owned()).font(display(16.0, 700.0)).color(theme.text).wrap();
    row()
        .w_full()
        .flex_wrap()
        .items_baseline()
        .gap(8.0)
        .mb(10.0)
        .child(name.shrink())
        .children(won.then(|| duel::pick(theme)))
        .child(figure(facts, 11.0, 400.0, theme.faint))
}

/// How somebody stands: above where everybody began, below it, or nobody can say yet.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    High,
    Low,
    Unsettled,
}

impl Tone {
    fn of(line: &Line) -> Self {
        match line.rating {
            _ if line.provisional => Self::Unsettled,
            START.. => Self::High,
            _ => Self::Low,
        }
    }

    fn color(self, theme: &Theme) -> Color {
        match self {
            Self::High => up(),
            Self::Low => down(),
            Self::Unsettled => theme.faint,
        }
    }
}

/// The columns of the table, and how wide all of them are.
fn columns(width: f32) -> ([f32; 8], f32) {
    let fixed = COLUMNS.iter().sum::<f32>() + 9.0 * GAP;
    let least = fixed + LEAST[0] + LEAST[1];
    let whole = width.max(least);
    let free = whole - fixed;
    let name = (free * 1.25 / 2.95).max(LEAST[0]);
    let [rank, trend, rating, record, form, change] = COLUMNS;
    ([rank, name, trend, free - name, rating, record, form, change], whole)
}

fn table(shown: &Shown, width: f32, theme: &Theme) -> El {
    let (columns, whole) = columns(width);
    let head = {
        let names =
            ["#", "Model", "Since it joined", "Rating, and how sure", "Rating", "Won–lost–tie", "Last 10", "Sitting"];
        let font = TextStyle { tracking: 0.84, ..body(10.5, 400.0) };
        let cells = names.iter().zip(columns).enumerate().map(|(n, (name, wide))| {
            let words = text(name.to_uppercase()).font(font).color(theme.faint).nowrap();
            let cell = row().w(wide).child(words);
            if matches!(n, 4 | 5 | 7) { cell.justify_end() } else { cell }
        });
        row().w(whole).h(30.0).items_center().gap(GAP).px(GAP).children(cells)
    };
    // All of the bands are on one scale.
    let lines = &shown.board.lines;
    let ends = lines.iter().flat_map(|line| {
        let range = line.range.filter(|_| shown.board.sure);
        range.map_or([line.rating; 2], |range| [range.low, range.high])
    });
    let (low, high) = ends.fold((START, START), |(low, high), end| (low.min(end), high.max(end)));
    let pad = (f64::from(high - low) * 0.06).max(20.0) as f32;
    let scale = [low as f32 - pad, high as f32 + pad];
    let rows = lines.iter().enumerate().map(|(at, line)| standing(shown, line, at, &columns, scale, theme).w(whole));
    let rows: Vec<El> = rows.collect();
    let table = col().w(whole).role("table").label_static("Standings").child(head).children(rows);
    if whole > width { col().w(width).scroll_x().child(table) } else { table }
}

fn standing(shown: &Shown, line: &Line, at: usize, columns: &[f32; 8], scale: [f32; 2], theme: &Theme) -> El {
    let played = line.record.played();
    let tone = Tone::of(line);
    let faint = |words: String| figure(words, 12.0, 400.0, theme.faint);
    let rank = faint(if played > 0 { (at + 1).to_string() } else { "–".into() });
    let state = match played {
        0 => "No rounds yet".to_owned(),
        _ if line.provisional => format!("{}, still settling", many(played as usize, "round")),
        _ => many(played as usize, "round"),
    };
    let state = format!("{state}{}", if line.gone { " · removed, results kept" } else { "" });
    let name = shown.name(&line.contender).to_owned();
    let title = text(name.clone()).font(TextStyle { line_height: 16.9, ..body(13.5, 600.0) }).color(theme.text);
    let title = title.truncate().help_when_truncated(name.clone()).shrink().min_w(0.0);
    let title = row().w_full().items_center().gap(8.0).child(dot(shown.colour(&line.contender))).child(title);
    let state = text(state).font(TextStyle { line_height: 14.4, ..body(11.5, 400.0) }).color(theme.faint).truncate();
    let who = col().w_full().child(title).child(state.pl(16.0));

    let rating =
        if played > 0 { format!("{}{}", line.rating, if line.provisional { "?" } else { "" }) } else { "—".into() };
    let ink = if tone == Tone::Unsettled { theme.faint } else { theme.text };
    let rating = figure(rating, 13.5, 500.0, ink);
    let sure = line.range.filter(|_| played > 0);
    let sure = sure.map(|range| format!("95% sure it is between {} and {}", range.low, range.high));
    let record = line.record;
    let record = figure(format!("{}–{}–{}", record.wins, record.losses, record.ties), 11.5, 400.0, theme.muted);
    let change = match line.change {
        0 => text("·").font(body(12.5, 400.0)).color(theme.faint).nowrap(),
        by => {
            let (sign, ink) = if by > 0 { ("▲", up()) } else { ("▼", down()) };
            figure(format!("{sign} {}", by.abs()), 11.5, 400.0, ink)
        }
    };
    let cells = [
        rank,
        who,
        spark(line, tone, theme),
        range(shown.board.sure.then_some(line), tone, columns[3], scale, theme),
        rating,
        record,
        form(&line.form),
        change,
    ];
    let cells = cells.into_iter().zip(columns).enumerate().map(|(n, (cell, wide))| {
        let cell = row().w(*wide).items_center().child(cell);
        let cell = if matches!(n, 4 | 5 | 7) { cell.justify_end() } else { cell };
        let cell = if let (4, Some(sure)) = (n, &sure) { cell.help(sure.clone()) } else { cell };
        if line.gone { cell.opacity(0.5) } else { cell }
    });
    let whole = row()
        .key(format!("standing {}", line.contender))
        .h(ROW)
        .items_center()
        .gap(GAP)
        .px(GAP)
        .radius(12.0)
        .role("row")
        .label(name)
        .hover_fill(oklcha(1.0, 0.0, 0.0, 0.03))
        .hover_motion(Anim::INSTANT, Anim::INSTANT);
    whole.child(el().pin(Some(0.0), Some(0.0), Some(0.0), None).h(1.0).fill(theme.line).inert()).children(cells)
}

/// Their rating since they joined, as a line without numbers.
fn spark(line: &Line, tone: Tone, theme: &Theme) -> El {
    let place = el().size(110.0, 26.0);
    let (Some(low), Some(high)) = (line.trend.iter().min(), line.trend.iter().max()) else { return place };
    let tall = (high - low).max(1) as f32;
    let y = |rating: i32| 22.0 - (rating - low) as f32 / tall * 18.0;
    let step = 104.0 / (line.trend.len() - 1).max(1) as f32;
    let points = line.trend.iter().enumerate().map(|(n, rating)| [n as f32 * step + 2.0, y(*rating)]);
    let points: Vec<[f32; 2]> = points.collect();
    let color = tone.color(theme);
    let end = points.last().copied().unwrap_or_default();
    let shape = Shape::new().stroke(points, 1.6, color);
    place.shape(shape.rounded_rect([end[0] - 2.5, end[1] - 2.5, 5.0, 5.0], 2.5, color)).a11y_hidden()
}

/// The rating on the scale all of them share, in what the same rounds could just as well have come to.
/// Until that is known there is only the scale.
fn range(line: Option<&Line>, tone: Tone, wide: f32, [low, high]: [f32; 2], theme: &Theme) -> El {
    const TALL: f32 = 22.0;
    let x = |rating: i32| (rating as f32 - low) / (high - low) * wide;
    let mut shape = Shape::new().rect([0.0, TALL / 2.0, wide, 1.0], theme.line);
    let place = el().size(wide, TALL).a11y_hidden();
    let Some(line) = line else { return place.shape(shape) };
    shape = shape.rect([x(START), 3.0, 1.0, TALL - 6.0], theme.line_strong);
    if line.record.played() == 0 {
        return place.shape(shape);
    }
    if let Some(range) = line.range {
        let (from, to) = (x(range.low), x(range.high));
        shape = match tone {
            Tone::Unsettled => stripes(shape, [from, 7.0, to - from, 8.0], oklcha(1.0, 0.0, 0.0, 0.16)),
            _ => shape.rounded_rect([from, 7.0, to - from, 8.0], 4.0, tone.color(theme).alpha(0.22)),
        };
    }
    let round = |shape: Shape, radius: f32, color| {
        shape.rounded_rect([x(line.rating) - radius, 11.0 - radius, 2.0 * radius, 2.0 * radius], radius, color)
    };
    place.shape(round(round(shape, 9.0, theme.background), 6.0, tone.color(theme)))
}

/// Stripes three points wide and three apart, from the lower left to the upper right.
fn stripes(shape: Shape, [left, top, wide, tall]: [f32; 4], color: Color) -> Shape {
    const EVERY: f32 = 6.0 * std::f32::consts::SQRT_2;
    let count = ((wide + tall) / EVERY).ceil() as i32;
    (0..=count).fold(shape, |shape, n| {
        let from = n as f32 * EVERY;
        let stripe = [[from, 0.0], [from + EVERY / 2.0, 0.0], [from + EVERY / 2.0 - tall, tall], [from - tall, tall]];
        let stripe: Vec<[f32; 2]> = within(&stripe, wide).into_iter().map(|[x, y]| [x + left, y + top]).collect();
        if stripe.len() < 3 { shape } else { shape.fill(stripe, color) }
    })
}

/// How their last ten went, as small squares.
fn form(marks: &[Mark]) -> El {
    const SIDE: f32 = 7.0;
    const EVERY: f32 = SIDE + 2.0;
    let shape = marks.iter().enumerate().fold(Shape::new(), |shape, (n, mark)| {
        shape.rounded_rect([n as f32 * EVERY, 0.0, SIDE, SIDE], 2.0, mark_color(*mark))
    });
    let words = marks.iter().map(|mark| match mark {
        Mark::Won => "won",
        Mark::Lost => "lost",
        Mark::Tie => "tie",
        Mark::Bad => "both bad",
    });
    let words = words.collect::<Vec<_>>().join(", ");
    let place = el().size(10.0 * EVERY, SIDE).shape(shape);
    if marks.is_empty() { place } else { place.help(format!("Oldest to newest: {words}")) }
}

/// Asks whether two are one model through two connections.
fn twins(shown: &Shown, theme: &Theme) -> Option<El> {
    let (a, b) = shown.twins.clone()?;
    let words = |words: &str| text(words.to_owned()).font(body(13.0, 400.0)).color(theme.soft);
    let bold = |id: &str| text(shown.name(id).to_owned()).font(body(13.0, 650.0)).color(theme.soft).nowrap();
    let asks = row()
        .grow(1.0)
        .min_w(0.0)
        .flex_wrap()
        .gaps(0.0, 4.0)
        .child(bold(&a))
        .child(words("and").nowrap())
        .child(bold(&b))
        .child(words("look like the same model through two connections. Count them as one?").wrap().shrink());
    let rounds = |id: &Arc<str>| {
        let line = shown.board.replay.row(id);
        line.map_or(0, |row| row.record.played())
    };
    // Whoever has played more keeps their name.
    let (to, from) = if rounds(&a) >= rounds(&b) { (a.clone(), b.clone()) } else { (b.clone(), a.clone()) };
    let merge = small(None, "Merge", false, theme).key("merge").on_press(move |app: &mut App, _: &mut Tx| {
        app.play(Play::Merge { from: Arc::clone(&from), to: Arc::clone(&to) });
    });
    let apart = quiet("Keep apart", theme).key("keep apart").on_press(move |app: &mut App, _: &mut Tx| {
        app.play(Play::KeepApart(Arc::clone(&a), Arc::clone(&b)));
    });
    let row = row().key("two alike").w_full().items_center().gap(10.0).px(14.0).py(10.0).radius(12.0);
    let row = row.fill(theme.raised).child(icon(&icons::BRANCH, icons::SMALL, theme.accent));
    Some(row.child(asks).child(merge).child(apart))
}

/// A button that is only its words.
pub fn quiet(label: &'static str, theme: &Theme) -> El {
    row()
        .items_center()
        .px(8.0)
        .py(4.0)
        .radius(13.0)
        .hover_group()
        .cursor(Cursor::Pointer)
        .label_static(label)
        .child(text(label).font(body(12.5, 400.0)).color(theme.faint).group_color(theme.text).nowrap())
}

/// Whose rounds count as somebody else's.
fn merges(shown: &Shown, theme: &Theme) -> Option<El> {
    let merged = &shown.settings.merged;
    let one = |(from, to): &(String, String)| {
        let words = format!("{} counts as {}", shown.name(from), shown.name(to));
        let id: Arc<str> = from.as_str().into();
        let split = row()
            .key("split")
            .h(22.0)
            .items_center()
            .px(9.0)
            .radius(11.0)
            .hover_fill(theme.hover)
            .cursor(Cursor::Pointer)
            .label(format!("Split: {words}"))
            .on_press(move |app: &mut App, _: &mut Tx| app.play(Play::Split(Arc::clone(&id))))
            .child(text("Split").font(body(12.0, 400.0)).color(theme.accent).nowrap());
        row()
            .key(format!("merged {from}"))
            .h(28.0)
            .items_center()
            .gap(8.0)
            .pl(12.0)
            .pr(4.0)
            .radius(14.0)
            .fill(theme.raised)
            .child(text(words).font(body(12.0, 400.0)).color(theme.muted).nowrap())
            .child(split)
    };
    (!merged.is_empty()).then(|| row().w_full().flex_wrap().gap(6.0).children(merged.iter().map(one)))
}

/// The round a mark stands for.
pub fn opens(place: El, round: &Arc<Round>) -> El {
    let round = Arc::clone(&round.id);
    place.cursor(Cursor::Pointer).on_press(move |app: &mut App, tx: &mut Tx| app.open_round(&round, tx))
}
