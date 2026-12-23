//! One reply opened up: its time part by part, what is known about it, and what was sent for it.

use rune::{Anim, Color, Curve, Cx, Effect, El, Span, TextStyle, Transition, Vec2, col, el, row, text};
use wackchatter_engine::Transcript;
use wackchatter_engine::inspect::{Inspection, Outcome, Phase, Search, Sign, Span as Lane, Tokens, Trace, Try, Turn};

use super::times::{grouped, seconds};
use super::{ending, filled, heading, sent, waiting};
use crate::app::App;
use crate::controls::scrolls;
use crate::faces::{Size, face};
use crate::theme::{SETTLE, Theme, body, display, mono};

const FACE: Size = Size { across: 22.0, letter: 11.0 };
/// Room for what a part is called.
const NAMES: f32 = 132.0;
/// Past this much of the way, what is said of a part is before it.
const FAR: f64 = 0.62;

pub fn view(app: &App, inspection: &Inspection, turn: &Turn, one: &Try, cx: &Cx<App>) -> El {
    let Some(chat) = &app.view.chat else { return el() };
    let theme = &app.look.theme;
    let live = one.outcome == Outcome::Live;
    let times = match &one.trace {
        Some(trace) => lanes(trace, one, theme),
        None if live => note("Its timeline appears when it finishes.", theme),
        None => boxed(
            "Written before tracing began",
            "Only its total time is known. Replies from now on are traced in full.",
            theme,
        ),
    };
    // Only what the engine found for this one, and not what it still has of another.
    let sheet = inspection.sheet.as_ref().filter(|sheet| sheet.of == one.key);
    let answered = inspection.look == app.inspect.look();
    let kept = match sheet {
        Some(sheet) => Some(sent::view(app, sheet, cx)),
        None if one.trace.is_some() && answered => {
            Some(col().w_full().gap(8.0).child(heading("What was sent", theme)).child(boxed(
                "Prompt not kept",
                "Only the last 10 replies of this session keep the prompt they sent. Its timeline is kept for good.",
                theme,
            )))
        }
        None => None,
    };
    let changes = sheet.filter(|sheet| !sheet.changes.is_empty()).map(|sheet| {
        let changes = sheet.changes.iter().map(|change| {
            let (sign, color) = match change.sign {
                Sign::Came => ("+", theme.lore),
                Sign::Went => ("−", theme.danger),
                Sign::Changed => ("~", super::edited()),
            };
            let words = body(11.5, 400.0);
            let sign = text(sign).font(TextStyle { weight: 500.0, ..mono(11.5) }).color(color);
            let what = text(change.text.as_str()).font(words).color(theme.soft).truncate().shrink();
            let chip = row().h(24.0).max_w_full().items_center().gap(5.0).px(9.0).radius(7.0).fill(theme.raised);
            chip.child(sign).child(what)
        });
        let changes = std::iter::once(heading("Since the one before", theme).mr(4.0)).chain(changes);
        row().w_full().flex_wrap().items_center().gap(5.0).children(changes)
    });
    let insertion = Effect { offset: Vec2::new(0.0, 6.0), ..Effect::opacity(0.0) };
    let whole = col()
        // Another one starts at its top.
        .key(format!("reply {}", one.key))
        .label_static("This reply")
        .gap(18.0)
        .pr(6.0)
        .transition(Transition { insertion, ..Transition::none() })
        .transition_motion(Curve::tween(0.3, SETTLE), Anim::INSTANT)
        .child(head(app, chat, turn, one))
        .child(times.key("times").instant_changes())
        .children((!live).then(|| facts(one, theme)).flatten().map(|facts| facts.key("facts").instant_changes()))
        .children(changes.map(|changes| changes.key("changes").instant_changes()))
        .children(kept.map(|kept| kept.key("sent").instant_changes()));
    scrolls(whole, theme)
}

/// Whose it is, how long it took, and how it ended.
fn head(app: &App, chat: &Transcript, turn: &Turn, one: &Try) -> El {
    let theme = &app.look.theme;
    let takes = turn.tries.iter().filter(|one| one.take.is_some()).count();
    let who = &chat.character;
    let mut words = match turn.number {
        _ if one.yours => "Written for you".into(),
        Some(number) => format!("Reply {number} · {}", who.name),
        None => format!("A try · {}", who.name),
    };
    if let Some(take) = one.take.filter(|_| takes > 1) {
        words += &format!(" · swipe {} of {takes}", take + 1);
    }
    let portrait = (!one.yours).then(|| face(theme, who.portrait.as_deref(), &who.name, false, FACE));
    let at = one.at.and_then(|at| app.dates.borrow().clock(at));
    let kicker = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .children(portrait)
        .child(text(words).font(body(12.5, 400.0)).color(theme.muted).truncate().grow(1.0).min_w(0.0))
        .children(at.map(|at| text(at).font(mono(10.5)).color(theme.faint).nowrap()));

    let big = TextStyle { tracking: -0.8, line_height: 40.0, ..display(40.0, 750.0) };
    let total = match one.total {
        Some(total) => text(seconds(total)),
        None => text(&*app.inspect.time.get()).live_text_reflow(&app.inspect.time),
    };
    let total = total.font(big).font_features([(*b"tnum", 1)]).color(theme.text).nowrap();
    let bad = matches!(one.outcome, Outcome::Stopped | Outcome::Failed | Outcome::Length | Outcome::Filtered);
    let end = el().max_w_full().px(9.0).py(2.0).radius(9.5).fill(if bad { theme.danger_soft } else { theme.raised });
    let end = end.child(text(ending(one)).font(mono(10.0)).color(if bad { theme.danger } else { theme.soft }).wrap());
    let times = one.trace.as_ref().and_then(|trace| splits(trace, one, theme));
    let whole = row().w_full().flex_wrap().items_baseline().gaps(8.0, 14.0);
    let whole = whole.child(total).children(times).child(end);
    col().w_full().gap(4.0).child(kicker).child(whole)
}

/// The times that matter most, in a line.
fn splits(trace: &Trace, one: &Try, theme: &Theme) -> Option<El> {
    let phases = one.phases();
    let of = |phase| phases.iter().find(|span| span.phase == phase).map(|span| span.long);
    let times = [("first token ", trace.first()), ("thinking ", of(Phase::Thinking)), ("writing ", of(Phase::Writing))];
    let (mut line, mut bright) = (String::new(), Vec::new());
    for (name, time) in times {
        let Some(time) = time else { continue };
        if !line.is_empty() {
            line += " · ";
        }
        line += name;
        let from = line.len();
        line += &seconds(time);
        bright.push(Span::new(from, line.len()).color(theme.text));
    }
    (!line.is_empty()).then(|| text(line).font(mono(11.0)).color(theme.muted).spans(bright).wrap())
}

/// Its time as it went by, on a clock of its own.
fn lanes(trace: &Trace, one: &Try, theme: &Theme) -> El {
    let end = trace.end.max(1.0);
    let ticks = [0.0, 0.25, 0.5, 0.75, 1.0].map(|share: f32| {
        const ROOM: f32 = 60.0;
        let tick = text(seconds(end * f64::from(share))).font(mono(9.5)).color(theme.faint).nowrap();
        let place = row().w(ROOM).pin_frac(Some(share), Some(0.0), None, None);
        match share {
            0.0 => place.child(tick),
            1.0 => place.justify_end().offset(-ROOM, 0.0).child(tick),
            _ => place.justify_center().offset(-ROOM / 2.0, 0.0).child(tick),
        }
    });
    let ticks = el().h(14.0).grow(1.0).children(ticks);
    let ticks = row().w_full().h(14.0).gap(12.0).child(el().w(NAMES)).child(ticks).a11y_hidden();
    let lanes = trace.lanes();
    let last = lanes.last().map(|lane| lane.phase);
    let lanes = lanes.iter().map(|lane| {
        let cut = trace.outcome.is_broken_off() && last == Some(lane.phase);
        let inside = matches!(lane.phase, Phase::Lore | Phase::Memory);
        let (name, more) = match lane.phase {
            Phase::Prompt => ("Building the prompt", None),
            Phase::Lore => ("Lore", None),
            Phase::Memory => ("Memory", None),
            Phase::Waiting => ("Waiting", Some("for the first token")),
            Phase::Thinking => ("Thinking", None),
            Phase::Writing | Phase::Whole => ("Writing", None),
        };
        let line = |size: f32| TextStyle { line_height: size * 1.25, ..body(size, 400.0) };
        let (size, color) = if inside { (12.0, theme.muted) } else { (12.5, theme.soft) };
        let name = text(name).font(line(size)).color(color).nowrap();
        let more = more.map(|more| text(more).font(line(10.5)).color(theme.faint).nowrap());
        let name = col().w(NAMES).pl(if inside { 14.0 } else { 0.0 }).child(name).children(more);
        row().w_full().items_center().gap(12.0).child(name).child(track(lane, end, value(lane, trace, one), cut, theme))
    });
    col().w_full().gap(3.0).child(ticks).children(lanes)
}

/// Where one part lies on the clock, and what there is to say about it beside its bar.
fn track(lane: &Lane, end: f64, value: String, cut: bool, theme: &Theme) -> El {
    let (from, to) = (lane.from / end, (lane.from + lane.long) / end);
    let line = theme.line;
    let quarters = move |[width, tall]: [f32; 2], _: f32| {
        (0..4).fold(rune::Shape::new(), |shape, n| {
            shape.rounded_rect([n as f32 * width / 4.0, 0.0, 1.0, tall], 0.0, line)
        })
    };
    let bar = el().w_frac((to - from) as f32).min_w(3.0).h(10.0).radius(3.0);
    let bar = filled(bar, lane.phase, theme);
    let bar = if lane.phase == Phase::Waiting { bar.border(1.0, waiting(theme)) } else { bar };
    let bar = bar.children(cut.then(|| {
        let mark = el().pin(None, Some(-4.0), Some(-3.0), Some(-4.0)).w(2.0);
        mark.radius(1.0).fill(theme.danger)
    }));
    let value = text(value).font(mono(10.0)).color(theme.muted).nowrap();
    let value = if to > FAR {
        row().pin_frac(None, Some(0.0), Some(1.0 - from as f32), None).pt(5.0).pr(8.0).child(value)
    } else {
        row().pin_frac(Some(to as f32), Some(0.0), None, None).pt(5.0).pl(8.0).child(value)
    };
    el().grow(1.0)
        .min_w(0.0)
        .h(26.0)
        .shape_with(quarters)
        .child(bar.pin_frac(Some(from as f32), Some(0.0), None, None).mt(8.0))
        .child(value)
}

fn value(lane: &Lane, trace: &Trace, one: &Try) -> String {
    let took = seconds(lane.long);
    let found = |search: Option<Search>| search.map_or(0, |search| search.found);
    match lane.phase {
        Phase::Lore => format!("{} fired", grouped(found(trace.lore))),
        Phase::Memory => format!("{} recalled", grouped(found(trace.memory))),
        Phase::Thinking => match trace.thought {
            Some(tokens) => format!("{took} · {} tokens", grouped(tokens)),
            None => took,
        },
        Phase::Writing => match (trace.outcome, one.written) {
            (Outcome::Stopped, _) => format!("{took} · stopped by you"),
            (Outcome::Filtered, _) => format!("{took} · stopped by the provider's filter"),
            (_, Some(written)) => {
                let rate = (written.count as f64 / (lane.long / 1000.0)).round();
                let rate = if lane.long > 0.0 && rate > 0.0 { format!(" · {rate}/s") } else { String::new() };
                format!("{took} · {} tokens{rate}", grouped(written.count))
            }
            _ => took,
        },
        Phase::Waiting => match trace.tries {
            Some(tries) => format!("{took} · asked {tries} times"),
            None => took,
        },
        Phase::Prompt | Phase::Whole => took,
    }
}

/// The model, and the tokens each way.
fn facts(one: &Try, theme: &Theme) -> Option<El> {
    let guessed = |tokens: Tokens| format!("{}{}", if tokens.guessed { "~" } else { "" }, grouped(tokens.count));
    let trace = one.trace.as_ref();
    let mut facts: Vec<(String, String, Option<&str>)> = Vec::new();
    if let Some(model) = &one.model {
        facts.push((model.rsplit('/').next().unwrap_or(model).into(), "Model".into(), Some(model)));
    }
    if let Some(read) = one.read {
        let cached = trace.and_then(|trace| trace.cached);
        let name = cached.map_or("Sent".into(), |cached| format!("Sent · {} cached", grouped(cached)));
        facts.push((guessed(read), name, None));
    }
    if let Some(written) = one.written {
        facts.push((guessed(written), "Written".into(), None));
    }
    if let Some(thought) = trace.and_then(|trace| trace.thought) {
        facts.push((grouped(thought), "Thinking".into(), None));
    }
    let count = facts.len();
    let ink: Color = theme.character.at(0.13, 0.018, 1.0);
    let facts = facts.into_iter().map(|(value, name, more)| {
        let value = text(value).font(mono(13.0)).color(theme.text).truncate();
        let name = text(name).font(body(11.0, 400.0)).color(theme.faint).wrap();
        // Beside one that says more, both lines of a fact get half of what is left.
        let lines = [value, name].map(|line| line.grow(1.0));
        let fact = col().grow(1.0).min_w(110.0).gap(2.0).px(12.0).py(9.0).fill(ink).children(lines);
        match more {
            Some(more) => fact.help(more),
            None => fact,
        }
    });
    let whole = row().w_full().flex_wrap().gap(1.0).fill(theme.line).clip_rounded(12.0).children(facts);
    (count > 0).then_some(whole)
}

fn note(words: &'static str, theme: &Theme) -> El {
    text(words).font(body(13.0, 400.0)).color(theme.muted).wrap()
}

/// Why something isn't there.
pub fn boxed(what: &'static str, why: impl Into<String>, theme: &Theme) -> El {
    let words = body(13.0, 400.0);
    col()
        .w_full()
        .gap(4.0)
        .px(17.0)
        .py(15.0)
        .radius(12.0)
        .border(1.0, theme.line_strong)
        .border_dash(3.0, 3.0)
        .child(text(what).font(TextStyle { weight: 550.0, ..words }).color(theme.soft).wrap())
        .child(text(why.into()).font(words).color(theme.muted).wrap())
}
