//! The chat as one line: which of its messages are in the memory, and which aren't yet.

use rune::{Color, Cursor, El, Shape, Span, TextStyle, Tx, col, el, oklcha, row, text};
use wackchatter_engine::Transcript;
use wackchatter_engine::memory::Covers;
use wackchatter_story::memory::Tick;

use crate::app::App;
use crate::inspect::grouped;
use crate::popup::shadow;
use crate::theme::{Theme, body, mono};

/// How tall the line is, and how far what marks a place in it goes beyond that.
const TALL: f32 = 10.0;
const BEYOND: f32 = 5.0;
/// A changed message is at least this wide, or nobody would see one among hundreds.
const LEAST: f32 = 2.0;
/// How much of a message is shown.
const LETTERS: usize = 90;

/// What is new, and what was changed since. The same in every theme, as they mean something.
pub fn new(alpha: f32) -> Color {
    oklcha(0.86, 0.12, 200.0, alpha)
}

pub fn changed(alpha: f32) -> Color {
    oklcha(0.84, 0.12, 75.0, alpha)
}

/// How wide each run is on a line this long.
fn widths(runs: &[(Tick, usize)], room: f32) -> Vec<f32> {
    // Whoever would get too little gets the least, and the others share what is left.
    let mut small = vec![false; runs.len()];
    loop {
        let taken = LEAST * small.iter().filter(|small| **small).count() as f32;
        let all: usize = runs.iter().zip(&small).filter(|(_, small)| !**small).map(|((_, long), _)| long).sum();
        let one = (room - taken).max(0.0) / all.max(1) as f32;
        let before = small.clone();
        for ((tick, long), small) in runs.iter().zip(&mut small) {
            *small |= *tick == Tick::Changed && one * (*long as f32) < LEAST;
        }
        if before == small {
            let wide = |((_, long), small): (&(Tick, usize), &bool)| if *small { LEAST } else { one * *long as f32 };
            return runs.iter().zip(&small).map(wide).collect();
        }
    }
}

/// Draws the runs, one after another.
fn strip(runs: &[(Tick, usize)], [room, tall]: [f32; 2], [accent, raised]: [Color; 2]) -> Shape {
    let mut left = 0.0;
    runs.iter().zip(widths(runs, room)).fold(Shape::new(), |shape, ((tick, _), wide)| {
        let from = left;
        left += wide;
        let all = [from, 0.0, wide, tall];
        match tick {
            Tick::In => shape.rounded_rect(all, 0.0, accent),
            Tick::Hidden => shape.rounded_rect(all, 0.0, accent.alpha(0.32 * accent.a)),
            Tick::Changed => shape.rounded_rect(all, 0.0, changed(1.0)),
            Tick::Out => shape.rounded_rect(all, 0.0, raised),
            // Only its outline: there is nothing of it in there.
            Tick::New => {
                let ink = new(0.55);
                let across = (wide - 2.0).max(0.0);
                shape
                    .rounded_rect([from, 0.0, wide.min(1.0), tall], 0.0, ink)
                    .rounded_rect([from + (wide - 1.0).max(0.0), 0.0, wide.min(1.0), tall], 0.0, ink)
                    .rounded_rect([from + 1.0, 0.0, across, 1.0], 0.0, ink)
                    .rounded_rect([from + 1.0, tall - 1.0, across, 1.0], 0.0, ink)
            }
        }
    })
}

/// `1.2k`
pub fn thousands(tokens: usize) -> String {
    match tokens {
        ..1000 => tokens.to_string(),
        1000..10_000 => format!("{:.1}k", tokens as f64 / 1000.0).replace(".0k", "k"),
        _ => format!("{:.0}k", tokens as f64 / 1000.0),
    }
}

pub fn view(app: &App, chat: &Transcript, covers: &Covers) -> Option<El> {
    let theme = &app.look.theme;
    if covers.ticks.is_empty() {
        return None;
    }
    let small = mono(11.0);
    let sum = |what: &'static str, many: usize, dot: El| {
        let words = format!("{} {what}", grouped(many as u64));
        let bright = grouped(many as u64).len();
        let words =
            text(words).font(small).color(theme.muted).spans(vec![Span::new(0, bright).color(theme.text)]).nowrap();
        (many > 0 || what == "in memory")
            .then(|| row().key(what).items_center().gap(6.0).child(dot.w(7.0).h(7.0).radius(2.0)).child(words))
    };
    let sums = [
        sum("in memory", covers.inside, el().fill(theme.accent)),
        sum("new", covers.fresh, el().border(1.0, new(1.0))),
        sum("changed", covers.changed, el().fill(changed(1.0))),
        sum("hidden", covers.hidden, el().fill(theme.accent.alpha(0.32))),
    ];
    let sums = row().w_full().flex_wrap().gaps(4.0, 14.0).children(sums.into_iter().flatten());

    let (runs, inks) = (covers.runs.clone(), [theme.accent, theme.raised]);
    let bars = el().w_full().h(TALL).clip_rounded(2.0).shape_with(move |size, _| strip(&runs, size, inks)).inert();
    let cut = (covers.cut > 0).then(|| {
        let (at, ink) = (covers.cut as f32 / covers.ticks.len() as f32, theme.muted);
        let line = el().pin(Some(0.0), Some(-BEYOND), Some(0.0), Some(-BEYOND)).inert();
        line.shape_with(move |[wide, tall], _| {
            let left = (at * wide).min(wide - 1.0);
            (0..(tall / 6.0).ceil() as usize)
                .fold(Shape::new(), |shape, n| shape.rounded_rect([left, 6.0 * n as f32, 1.0, 3.0], 0.0, ink))
        })
    });
    let line = el()
        .key("messages in memory")
        .w_full()
        .h(TALL)
        .cursor(Cursor::Crosshair)
        .on_pointer_move_local(|app: &mut App, at, _: &mut Tx| app.memory.pointed = Some([at.x, at.w]))
        .on_hover_change(|app: &mut App, on, _: &mut Tx| {
            if !on {
                app.memory.pointed = None;
            }
        })
        .a11y_hidden()
        .child(bars)
        .children(cut)
        .children(app.memory.pointed.and_then(|at| tip(at, chat, covers, theme)));
    let saves =
        if covers.spares > 0 { format!(" · hiding saves {}", thousands(covers.spares)) } else { String::new() };
    let cost = format!("Memory {} tokens{saves}", thousands(covers.tokens));
    let cost = text(cost).font(mono(10.5)).color(theme.faint).nowrap();
    // What is said about a message lies over what comes next.
    Some(col().key("coverage").w_full().gap(8.0).paint_order(1).child(sums).child(line).child(cost))
}

/// The message under the pointer, and where it stands.
fn tip([x, wide]: [f32; 2], chat: &Transcript, covers: &Covers, theme: &Theme) -> Option<El> {
    let x = x.clamp(0.0, wide - 1.0);
    let n = (x / wide * covers.ticks.len() as f32) as usize;
    let (tick, message) = (covers.ticks.get(n)?, chat.rows.get(n)?);
    let state = match tick {
        Tick::In => "in memory",
        Tick::Hidden => "in memory, hidden",
        Tick::Changed => "changed since",
        Tick::New => "new",
        Tick::Out => "left out",
    };
    let head = text(format!("#{} · {state}", n + 1)).font(mono(10.5)).color(theme.faint).nowrap();
    let said = text(format!("{}: {}", message.name, beginning(&message.source)));
    let said = said.font(TextStyle { line_height: 17.4, ..body(12.0, 400.0) }).color(theme.soft);
    let place = if x > wide / 2.0 { [None, Some(wide - x)] } else { [Some(x), None] };
    Some(
        col()
            .key("message under the pointer")
            .pin(place[0], Some(18.0), place[1], None)
            .max_w(300.0)
            .px(10.0)
            .py(6.0)
            .radius(10.0)
            .fill(theme.solid)
            .border(1.0, theme.line_strong)
            .box_shadow(shadow())
            .instant_changes()
            .inert()
            .child(head)
            .child(said.wrap().wrap_anywhere().shrink().min_w(0.0)),
    )
}

/// How a message begins.
fn beginning(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.char_indices().nth(LETTERS - 2) {
        _ if flat.is_empty() => "(empty)".into(),
        Some((end, _)) if flat.chars().count() > LETTERS => format!("{}…", &flat[..end]),
        _ => flat,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_changed_message_among_hundreds_can_be_seen() {
        let runs = [(Tick::In, 299), (Tick::Changed, 1), (Tick::In, 299), (Tick::New, 1)];
        let wide = widths(&runs, 382.0);
        assert_eq!(wide[1], LEAST);
        assert!((wide.iter().sum::<f32>() - 382.0).abs() < 0.01 && wide[3] < 1.0, "{wide:?}");
        assert_eq!(widths(&[(Tick::Changed, 3), (Tick::Out, 1)], 8.0), [6.0, 2.0]);
    }

    #[test]
    fn a_few_words_say_which_message_it_is() {
        assert_eq!(beginning(" The\n\nlamp  is lit. "), "The lamp is lit.");
        assert_eq!(beginning(" \n "), "(empty)");
        let long = "é".repeat(91);
        assert_eq!(beginning(&long).chars().count(), 89);
        assert_eq!(beginning(&long[2..]).chars().count(), 90);
        assert_eq!([999, 1000, 1240, 9_960, 48_600].map(thousands), ["999", "1k", "1.2k", "10k", "49k"]);
    }
}
