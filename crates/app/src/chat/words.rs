//! Text, set the way 3.x's page set it.

use std::ops::Range;
use std::rc::Rc;

use rune::text::{RichLayoutOptions, SpanBox, SpanStyle, measure_lines_styled, measure_styled};
use rune::{Color, ColorSpan, El, Link, SelectionStyle, Span, TextStyle, Tx, rich, text};
use wackchatter_story::color::{Rgb, along};
use wackchatter_story::markdown::{Ink, Run, Words};
use wackchatter_story::palette::Speech;

use crate::app::App;
use crate::theme::{Theme, solid};

/// Code between backticks: its size beside the text's, the room inside its box and around it, and
/// between its letters.
const CODE: f32 = 0.85;
const CODE_PAD: [f32; 2] = [0.4, 0.2];
const CODE_GAP: f32 = 3.0;
const CODE_TRACKING: f32 = 0.8;

/// What speech is written in.
#[derive(Clone, Debug)]
pub enum Voice {
    /// The same as everything around it.
    Plain,
    One(Color),
    /// A gradient, from the opening mark to the closing one.
    Many(Rc<[Rgb]>),
}

impl Voice {
    pub fn new(speech: &Speech, yours: bool, theme: &Theme) -> Self {
        match speech {
            Speech::Plain => Self::Plain,
            Speech::Theirs => Self::One(if yours { theme.me } else { theme.speech }),
            Speech::Colors(colors) => match colors.as_slice() {
                [] => Self::Plain,
                [one] => Self::One(solid(*one)),
                many => Self::Many(many.into()),
            },
        }
    }

    /// For reasoning, which is too quiet for a gradient.
    pub fn flat(self) -> Self {
        match self {
            Self::Many(colors) => colors.first().map_or(Self::Plain, |first| Self::One(solid(*first))),
            one => one,
        }
    }
}

/// What text is written with, whatever it says.
#[derive(Clone, Copy, Debug)]
pub struct Pen<'a> {
    pub theme: &'a Theme,
    pub voice: &'a Voice,
    /// How heavy strong words are.
    pub strong: f32,
}

/// Everything about some text that isn't its colour.
struct Shape {
    spans: Vec<Span>,
    styles: Vec<SpanStyle>,
    boxes: Vec<(Range<usize>, SpanBox)>,
    /// What the boxes add to a line that has them all on it.
    room: f32,
}

impl Shape {
    fn new(words: &Words, style: TextStyle, pen: Pen<'_>) -> Self {
        let mut shape = Self { spans: Vec::new(), styles: Vec::new(), boxes: Vec::new(), room: 0.0 };
        for Run { range, look } in &words.runs {
            if !(look.strong || look.slanted || look.code) {
                continue;
            }
            let mut span = Span::new(range.start, range.end);
            span.italic = look.slanted;
            span.weight = look.strong.then_some(pen.strong);
            if look.code {
                let size = style.size * CODE;
                span = span.mono().size(size);
                shape.styles.push(SpanStyle::new(range.start, range.end).letter_spacing(CODE_TRACKING));
                shape.chip(&words.text, range.clone(), size, pen.theme);
            }
            shape.spans.push(span);
        }
        shape
    }

    /// The box code stands in. The room around it belongs to its neighbours.
    fn chip(&mut self, text: &str, range: Range<usize>, size: f32, theme: &Theme) {
        let [pad_x, pad_y] = CODE_PAD.map(|pad| pad * size);
        self.room += 2.0 * (pad_x + CODE_GAP);
        let before = text[..range.start].char_indices().next_back().filter(|(_, letter)| *letter != '\n');
        if let Some((at, letter)) = before {
            let gap = at..at + letter.len_utf8();
            match self.boxes.last_mut() {
                Some((last, both)) if *last == gap => *both = both.pad(CODE_GAP),
                // Another box of code, right up against this one.
                Some((last, _)) if last.end > at => {}
                _ => self.boxes.push((gap, SpanBox::new().pad_x(0.0, CODE_GAP))),
            }
        }
        let after = range.end;
        self.boxes.push((range, SpanBox::new().bg(theme.code_back).pad(pad_x).pad_y(pad_y, pad_y).corners([4.0; 4])));
        if let Some(letter) = text[after..].chars().next().filter(|letter| *letter != '\n') {
            self.boxes.push((after..after + letter.len_utf8(), SpanBox::new().pad_x(CODE_GAP, 0.0)));
        }
    }
}

/// Draws text that is in `style` and `color` where nothing in it says otherwise, in a column this
/// wide.
pub fn draw(words: &Words, style: TextStyle, color: Color, width: f32, pen: Pen<'_>) -> El {
    let theme = pen.theme;
    let shape = Shape::new(words, style, pen);
    let mut colors: Vec<ColorSpan> = Vec::new();
    let mut paint = |range: Range<usize>, color| {
        colors.push(ColorSpan::new(range.start as u32, range.end as u32, color));
    };
    let mut lines = None;
    for run in &words.runs {
        let range = run.range.clone();
        match run.look.ink {
            Ink::Inherit => {}
            Ink::Emphasis => paint(range, theme.muted),
            Ink::Strong => paint(range, theme.text),
            Ink::Link => paint(range, theme.link),
            Ink::Code => paint(range, theme.code),
            Ink::Speech => match pen.voice {
                Voice::Plain => {}
                Voice::One(color) => paint(range, *color),
                Voice::Many(colors) => {
                    let lines = lines.get_or_insert_with(|| lines_of(words, &shape.spans, style, width));
                    for part in within(range, lines) {
                        gradient(&words.text, part, colors, &mut paint);
                    }
                }
            },
        }
    }

    let links = words.links.iter().map(|link| &link.range);
    let mut drawn = if shape.spans.is_empty() && words.links.is_empty() {
        text(words.text.as_str()).color_spans_shared(colors.into())
    } else {
        let underlined = links.map(|range| Span::new(range.start, range.end).underline(theme.link));
        let colored = colors.into_iter().map(ColorSpan::to_span);
        rich(words.text.as_str(), shape.spans.iter().cloned().chain(colored).chain(underlined).collect())
    };
    if !shape.boxes.is_empty() {
        drawn = drawn.span_styles(shape.styles).span_boxes(shape.boxes);
        if words.runs.first().is_some_and(|run| run.look.code && run.range.start == 0) {
            drawn = drawn.text_indent(CODE_GAP);
        }
    }
    let struck = words.runs.iter().filter(|run| run.look.struck).map(|run| (run.range.start, run.range.end, None));
    drawn = drawn.strikes(struck);
    for link in words.links.iter().filter(|link| !link.url.is_empty()) {
        drawn = drawn.link(Link::new(link.range.clone(), link.url.as_str()));
    }
    if !words.links.is_empty() {
        drawn = drawn.on_link(|_: &mut App, url, tx: &mut Tx| _ = tx.open_url(url));
    }
    selectable(drawn.font(style).color(color).wrap().wrap_anywhere(), theme)
}

/// Text that can be selected. What is selected is one colour, whatever it was written in.
pub fn selectable(text: El, theme: &Theme) -> El {
    let style = SelectionStyle::new(theme.selection).ink(theme.text).inactive(theme.selection, Some(theme.text));
    text.selectable(true).selection_style(style)
}

/// How wide text would like to be, and how wide it has to be to keep its longest word whole.
pub fn widths(words: &Words, style: TextStyle, pen: Pen<'_>) -> (f32, f32) {
    let shape = Shape::new(words, style, pen);
    let measure = |text: &str, spans: &[Span], styles: &[SpanStyle]| {
        measure_styled(text, spans, styles, style, None, RichLayoutOptions::new()).0
    };
    let whole = measure(&words.text, &shape.spans, &shape.styles) + shape.room;
    // The longest is long enough to go by, and strong everywhere if it is anywhere.
    let longest = words.text.split_whitespace().max_by_key(|word| word.len()).unwrap_or_default();
    let mut span = Span::new(0, longest.len());
    span.weight = shape.spans.iter().find_map(|span| span.weight);
    span.mono = shape.spans.iter().any(|span| span.mono);
    (whole, (measure(longest, &[span], &[]) + shape.room.min(2.0 * CODE_GAP + CODE_PAD[0] * style.size)).min(whole))
}

/// How wide a heading should be for its lines to come out about as long as each other: as narrow as
/// it goes without taking another. Rune only fills them one by one.
pub fn balanced(text: &str, style: TextStyle, most: f32) -> f32 {
    let size = |width| measure_styled(text, &[], &[], style, Some(width), RichLayoutOptions::new());
    let (_, tall) = size(most);
    if tall < 1.5 * style.line_height {
        return most;
    }
    let (mut narrow, mut wide) = (0.0, most);
    while wide - narrow > 1.0 {
        let middle = (narrow + wide) / 2.0;
        let (across, down) = size(middle);
        // A word that is too long sticks out instead of taking another line.
        let fits = down <= tall + 0.5 && across <= middle;
        *(if fits { &mut wide } else { &mut narrow }) = middle;
    }
    wide
}

/// The lines a paragraph wraps to.
fn lines_of(words: &Words, spans: &[Span], style: TextStyle, width: f32) -> Vec<Range<usize>> {
    let text = &words.text;
    // Hardly any letter is as wide as it is tall, so this fits on a line.
    if text.chars().count() as f32 * style.size <= width && !text.contains('\n') {
        return std::iter::once(0..text.len()).collect();
    }
    let options = RichLayoutOptions::new().wrap_anywhere();
    measure_lines_styled(text, spans, style, Some(width), options).into_iter().map(|(line, _)| line).collect()
}

/// The parts of a range that are on each line.
fn within(range: Range<usize>, lines: &[Range<usize>]) -> impl Iterator<Item = Range<usize>> {
    let parts = lines.iter().map(move |line| line.start.max(range.start)..line.end.min(range.end));
    parts.filter(|part| part.start < part.end)
}

/// Rune can't lay a gradient over part of a paragraph, so each letter gets its own step of it.
fn gradient(text: &str, range: Range<usize>, colors: &[Rgb], paint: &mut impl FnMut(Range<usize>, Color)) {
    let words = text[range.clone()].trim_end();
    let letters = words.chars().count() as f64;
    for (n, (at, letter)) in words.char_indices().enumerate() {
        if !letter.is_whitespace()
            && let Some(color) = along(colors, (n as f64 + 0.5) / letters)
        {
            let start = range.start + at;
            paint(start..start + letter.len_utf8(), solid(color));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gradient_starts_again_on_every_line() {
        let lines = [0..10, 11..20, 21..30];
        assert_eq!(within(5..25, &lines).collect::<Vec<_>>(), [5..10, 11..20, 21..25]);
        assert_eq!(within(12..15, &lines).next(), Some(12..15));
        assert_eq!(within(10..11, &lines).count(), 0);
        let mut painted = Vec::new();
        let ends = [[0.0, 0.0, 0.0], [255.0, 255.0, 255.0]];
        gradient("a \"b c\" d", 2..7, &ends, &mut |range, color: Color| painted.push((range, color.r)));
        assert_eq!(painted.iter().map(|(range, _)| range.start).collect::<Vec<_>>(), [2, 3, 5, 6]);
        assert!(painted.is_sorted_by(|a, b| a.1 < b.1));
    }
}
