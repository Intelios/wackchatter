//! What was sent for a reply: part by part, each to unfold, or the request as it went off.
//!
//! A prompt can be as long as a book, and only as much of it is laid out as there is to see. So a
//! text is cut into pieces, and every piece is a row of a list.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use rune::{
    Anim, Color, Cursor, Cx, El, GrowthSpec, Shape, TextStyle, Tx, VirtualDocumentCopyRange, col, el, row, text,
};
use wackchatter_engine::inspect::{Block, Line, Mark, Sheet};
use wackchatter_story::prompt::Role;

use super::reply::boxed;
use super::times::grouped;
use super::{dot, edited, heading};
use crate::app::{App, timers};
use crate::controls::{QUICK, scrolls};
use crate::find::{Area, Place, Text, Way};
use crate::icons::{self, icon};
use crate::margin::Tool;
use crate::theme::{Theme, body, mono};

const HERE: Area = Area::Tool(Tool::Inspect);
/// The newest messages of a chat are the ones that matter, and the others are a press away.
const NEWEST: usize = 8;
/// How long a piece of a text gets, in bytes.
const PIECE: usize = 1_000;
/// How long the button says that it was copied, in seconds.
const COPIED: f64 = 1.4;

/// Letters as a prompt has them, and as the request does.
const PROSE: TextStyle = TextStyle { line_height: 19.55, ..mono(11.5) };
const RAW: TextStyle = TextStyle { line_height: 18.7, ..mono(11.0) };
/// Where the text of a part begins, under its name.
const INDENT: f32 = 82.0;

/// What is unfolded of what was sent.
#[derive(Default)]
pub struct Sent {
    sheet: Option<Arc<Sheet>>,
    pub raw: bool,
    /// The parts that are open, by their place in the prompt.
    open: HashMap<usize, Open>,
    items: Rc<[Item]>,
    /// Another one with every change to the rows.
    version: u64,
    /// Until when the button says that it was copied.
    copied: Option<f64>,
}

/// How much of a part is unfolded, if it is a stretch of the chat.
#[derive(Debug, Default)]
struct Open {
    all: bool,
    message: Option<usize>,
}

/// A row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Item {
    /// The messages that were left out.
    Dropped,
    Block(usize),
    /// Some of the text of an open part.
    Text(Piece),
    /// The messages of a part before these.
    Before {
        block: usize,
        count: usize,
    },
    /// A message on one line.
    Message {
        block: usize,
        line: usize,
    },
    /// Some of one that is open.
    Whole(Piece),
    Gone(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Piece {
    block: usize,
    line: usize,
    part: Range<usize>,
    /// It is the last thing in its part.
    ends: bool,
}

/// Cuts a text where a line ends, or between two words where a line goes on and on.
fn pieces(text: &str) -> Vec<Range<usize>> {
    let mut pieces = Vec::new();
    let mut from = 0;
    while text.len() - from > PIECE + PIECE / 2 {
        let most = &text[from..text.floor_char_boundary(from + PIECE)];
        let (end, next) = match (most.rfind('\n'), most.rfind(' ')) {
            // Each begins on a line of its own as it is.
            (Some(at), _) => (from + at, from + at + 1),
            (None, Some(at)) => (from + at + 1, from + at + 1),
            (None, None) => (from + most.len(), from + most.len()),
        };
        pieces.push(from..end);
        from = next;
    }
    pieces.push(from..text.len());
    pieces
}

impl Sent {
    /// Shows this one from now on.
    pub fn take(&mut self, sheet: Option<&Arc<Sheet>>) {
        if self.sheet.as_ref().map(Arc::as_ptr) != sheet.map(Arc::as_ptr) {
            self.sheet = sheet.cloned();
            self.lay_out();
        }
    }

    pub fn turn(&mut self, block: usize) {
        if self.open.remove(&block).is_none() {
            self.open.insert(block, Open::default());
        }
        self.lay_out();
    }

    fn turn_message(&mut self, block: usize, line: usize) {
        if let Some(open) = self.open.get_mut(&block) {
            open.message = (open.message != Some(line)).then_some(line);
            self.lay_out();
        }
    }

    fn show_all(&mut self, block: usize) {
        if let Some(open) = self.open.get_mut(&block) {
            open.all = true;
            self.lay_out();
        }
    }

    /// Lists everything that is unfolded.
    fn lay_out(&mut self) {
        let mut items = Vec::new();
        if let Some(sheet) = &self.sheet {
            let first = sheet.blocks.iter().position(|block| block.history);
            for (n, block) in sheet.blocks.iter().enumerate() {
                if first == Some(n) && sheet.dropped > 0 {
                    items.push(Item::Dropped);
                }
                items.push(Item::Block(n));
                if let Some(open) = self.open.get(&n) {
                    unfold(n, block, open, &mut items);
                }
            }
            items.extend((0..sheet.gone.len()).map(Item::Gone));
        }
        self.items = items.into();
        self.version += 1;
    }

    /// Everything that was sent, for whoever looks for something in it.
    pub fn say<'a>(&'a self, texts: &mut Vec<Text<'a>>) -> bool {
        let Some(sheet) = &self.sheet else { return false };
        if self.raw {
            let parts = pieces(&sheet.raw).into_iter().enumerate();
            texts.extend(parts.map(|(n, part)| Text::new(Place::Raw(n), Some(raw_piece(n)), &sheet.raw[part])));
            return true;
        }
        for (block, of) in sheet.blocks.iter().enumerate() {
            let open = self.open.contains_key(&block);
            for (line, said) in of.lines.iter().enumerate() {
                texts.extend(pieces(&said.text).into_iter().map(|part| {
                    let key = open.then(|| piece([block, line, part.start]));
                    Text::new(Place::Sent(block, line, part.start), key, &said.text[part])
                }));
            }
        }
        true
    }

    /// Unfolds the part this is in, and says where it is.
    pub fn show(&mut self, block: usize, line: usize, from: usize) -> Way {
        let of = self.sheet.as_ref()?.blocks.get(block)?;
        let (history, count) = (of.history, of.lines.len());
        let open = self.open.entry(block).or_default();
        if history {
            open.all |= line + NEWEST < count;
            open.message = Some(line);
        }
        self.lay_out();
        Some(("margin".into(), format!("text {block} {line} {from}")))
    }

    /// Everything, for the clipboard.
    fn words(&self) -> String {
        let Some(sheet) = &self.sheet else { return String::new() };
        if self.raw {
            return sheet.raw.to_string();
        }
        let lines = sheet.blocks.iter().flat_map(|block| &block.lines);
        lines.map(|line| format!("[{}]\n{}", said_by(line.role), line.text)).collect::<Vec<_>>().join("\n\n")
    }

    /// Takes back what the button says. Says whether it has to be drawn.
    pub fn go_on(&mut self, tx: &mut Tx) -> bool {
        let Some(until) = self.copied else { return false };
        if tx.clock() < until {
            tx.wake_at_key(timers::COPIED, until);
            return false;
        }
        self.copied = None;
        true
    }

    /// What is selected, from one row to another.
    fn copy(items: &[Item], sheet: &Sheet, range: &VirtualDocumentCopyRange) -> Option<String> {
        let (start, end) = (range.start(), range.end());
        let mut copied = String::new();
        let mut last: Option<(&Line, usize)> = None;
        for (n, item) in items.iter().enumerate().take(end.row_index() + 1).skip(start.row_index()) {
            let Item::Text(piece) = item else { continue };
            let line = &sheet.blocks[piece.block].lines[piece.line];
            let part = &line.text[piece.part.clone()];
            let from = if n == start.row_index() { start.byte_offset().min(part.len()) } else { 0 };
            let to = if n == end.row_index() { end.byte_offset().min(part.len()) } else { part.len() };
            match last {
                // What was between two pieces belongs to neither.
                Some((before, at)) if std::ptr::eq(before, line) => copied += &line.text[at..piece.part.start],
                Some(_) => copied += "\n\n",
                None => {}
            }
            copied += part.get(from..to)?;
            last = Some((line, piece.part.end));
        }
        (!copied.is_empty()).then_some(copied)
    }
}

/// Lists what is in an open part.
fn unfold(n: usize, block: &Block, open: &Open, items: &mut Vec<Item>) {
    let cut = |line: usize| {
        let parts = pieces(&block.lines[line].text);
        parts.into_iter().map(move |part| Piece { block: n, line, part, ends: false })
    };
    if block.history {
        let count = if open.all { 0 } else { block.lines.len().saturating_sub(NEWEST) };
        if count > 0 {
            items.push(Item::Before { block: n, count });
        }
        for line in count..block.lines.len() {
            if open.message == Some(line) {
                items.extend(cut(line).map(Item::Whole));
            } else {
                items.push(Item::Message { block: n, line });
            }
        }
    } else {
        items.extend((0..block.lines.len()).flat_map(cut).map(Item::Text));
        if let Some(Item::Text(piece)) = items.last_mut() {
            piece.ends = true;
        }
    }
}

/// What a piece of a part is called, and one of all of it as it went off.
fn piece([block, line, from]: [usize; 3]) -> String {
    format!("piece {block} {line} {from}")
}

fn raw_piece(n: usize) -> String {
    format!("raw piece {n}")
}

const fn said_by(role: Role) -> &'static str {
    match role {
        Role::System => "system",
        Role::User => "user",
        Role::Assistant => "assistant",
    }
}

/// A row of the request as it went off.
pub fn raw_row(n: usize) -> String {
    format!("raw {n}")
}

fn name(items: &[Item], n: usize) -> Cow<'static, str> {
    match items.get(n) {
        None => "none".into(),
        Some(Item::Dropped) => "dropped".into(),
        Some(Item::Block(block)) => format!("part {block}").into(),
        Some(Item::Text(piece) | Item::Whole(piece)) => {
            format!("text {} {} {}", piece.block, piece.line, piece.part.start).into()
        }
        Some(Item::Before { block, .. }) => format!("before {block}").into(),
        Some(Item::Message { block, line }) => format!("message {block} {line}").into(),
        Some(Item::Gone(n)) => format!("gone {n}").into(),
    }
}

pub fn view(app: &App, sheet: &Arc<Sheet>, cx: &Cx<App>) -> El {
    let theme = &app.look.theme;
    let sent = &app.inspect.sent;
    let over = sheet.over.map(|over| {
        let (whole, over) = (grouped(sheet.tokens as u64), grouped(over as u64));
        let why = format!(
            "The prompt needs about {whole} tokens before any chat history, {over} over what the model can read."
        );
        boxed("It doesn’t fit", why, theme).border(1.0, theme.danger_line)
    });
    let content = if sent.raw { raw(app, sheet, cx) } else { blocks(app, sheet) };
    col().w_full().gap(8.0).child(bar(app, sheet)).children(over).child(content)
}

/// How long it is, how it is shown, and the button that copies it.
fn bar(app: &App, sheet: &Sheet) -> El {
    let theme = &app.look.theme;
    let sent = &app.inspect.sent;
    let way = |label: &'static str, raw: bool| {
        let on = sent.raw == raw;
        let words = text(label).font(body(12.0, 400.0)).color(if on { theme.text } else { theme.faint }).nowrap();
        let way = row().h(26.0).center().px(10.0).radius(7.0).cursor(Cursor::Pointer).label_static(label).checked(on);
        let way = way.child(words).on_press(move |app: &mut App, _: &mut Tx| app.inspect.show_raw(raw));
        if on { way.fill(theme.hover) } else { way }
    };
    let ways = row().padding(3.0).radius(10.0).fill(theme.raised).child(way("Blocks", false)).child(way("Raw", true));
    let (sign, label) = if sent.copied.is_some() { (&icons::CHECK, "Copied") } else { (&icons::COPY, "Copy") };
    let copy = row()
        .h(30.0)
        .items_center()
        .gap(6.0)
        .px(11.0)
        .radius(15.0)
        .border(1.0, theme.line)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .cursor(Cursor::Pointer)
        .label_static(label)
        .on_press(|app: &mut App, tx: &mut Tx| {
            let sent = &mut app.inspect.sent;
            tx.copy(sent.words());
            sent.copied = Some(tx.clock() + COPIED);
        })
        .child(icon(sign, icons::SMALL, theme.muted).group_color(theme.text))
        .child(text(label).font(body(12.0, 400.0)).color(theme.muted).group_color(theme.text).nowrap());
    let what = heading(format!("What was sent · ~{} tokens", grouped(sheet.tokens as u64)), theme);
    row().w_full().items_center().gap(8.0).child(what.truncate().grow(1.0).min_w(0.0)).child(ways).child(copy)
}

/// The request, in a box that scrolls on its own.
fn raw(app: &App, sheet: &Arc<Sheet>, cx: &Cx<App>) -> El {
    let theme = &app.look.theme;
    let parts: Rc<[Range<usize>]> = pieces(&sheet.raw).into();
    let (words, color) = (Arc::clone(&sheet.raw), theme.soft);
    let copied = (Arc::clone(&sheet.raw), Rc::clone(&parts));
    let list = col()
        .w_full()
        .selection_group(true)
        .growth(GrowthSpec::default())
        .virtual_rows(
            parts.len(),
            200.0,
            |_: &App, n| raw_row(n).into(),
            move |app: &App, n| {
                let part = parts.get(n).cloned().unwrap_or_default();
                let words = prose(&words[part], RAW, color).key(raw_piece(n)).selectable(true);
                app.marks(HERE, col().w_full().child(words))
            },
        )
        .virtual_document_copy(0, move |range| {
            let (words, parts) = &copied;
            let at = |end: &rune::VirtualDocumentEndpoint| Some(parts.get(end.row_index())?.start + end.byte_offset());
            words.get(at(range.start())?..at(range.end())?).map(Into::into)
        });
    let dark = theme.character.at(0.1, 0.015, 0.7);
    let whole = col()
        .key(format!("raw of {}", sheet.of))
        .w_full()
        .max_h(0.6 * cx.window_height())
        .px(17.0)
        .py(15.0)
        .radius(12.0)
        .fill(dark)
        .border(1.0, theme.line)
        .child(list);
    scrolls(whole, theme)
}

fn prose(words: &str, style: TextStyle, color: Color) -> El {
    // An empty line has its height too.
    let words = if words.is_empty() { "\u{200b}" } else { words };
    text(words).font(style).color(color).wrap().wrap_anywhere().w_full()
}

fn blocks(app: &App, sheet: &Arc<Sheet>) -> El {
    let sent = &app.inspect.sent;
    let copied = (Rc::clone(&sent.items), Arc::clone(sheet));
    col()
        .key("parts")
        .w_full()
        .selection_group(true)
        .growth(GrowthSpec::default())
        .virtual_rows(sent.items.len(), 36.0, |app: &App, n| name(&app.inspect.sent.items, n), build)
        .virtual_rows_version(sent.version)
        .virtual_document_copy(sent.version, move |range| Sent::copy(&copied.0, &copied.1, range))
}

fn build(app: &App, n: usize) -> El {
    let sent = &app.inspect.sent;
    let (Some(sheet), Some(item)) = (&sent.sheet, sent.items.get(n)) else { return el() };
    let theme = &app.look.theme;
    // Of the same darkness as an open part, whose rows these are.
    let inside = |ends: bool| {
        let inside = col().w_full().pl(INDENT).pr(10.0).fill(opened(theme));
        if ends { inside.pb(12.0).corners([0.0, 0.0, 10.0, 10.0]) } else { inside }
    };
    let ends = !matches!(sent.items.get(n + 1), Some(Item::Text(_) | Item::Message { .. } | Item::Whole(_)));
    match item {
        Item::Dropped => dropped(sheet.dropped, theme),
        Item::Block(n) => {
            let block = &sheet.blocks[*n];
            head(*n, block, sent.open.contains_key(n), theme).pt(if *n == 0 && sheet.dropped == 0 { 0.0 } else { 2.0 })
        }
        Item::Text(piece) => {
            let line = &sheet.blocks[piece.block].lines[piece.line];
            let above = if piece.part.start > 0 {
                0.0
            } else if piece.line == 0 {
                2.0
            } else {
                10.0
            };
            let words = prose(&line.text[piece.part.clone()], PROSE, theme.soft).selectable(true);
            let words = words.key(self::piece([piece.block, piece.line, piece.part.start]));
            app.marks(HERE, inside(piece.ends).child(words.mt(above)))
        }
        Item::Before { block, count } => {
            let block = *block;
            let words = text(format!("Show the {count} before these")).font(body(12.0, 400.0)).color(theme.accent);
            let button = row().py(4.0).cursor(Cursor::Pointer).child(words);
            let button = button.on_press(move |app: &mut App, _: &mut Tx| app.inspect.sent.show_all(block));
            inside(false).pt(2.0).items_start().child(button)
        }
        Item::Message { block, line } => {
            let said = &sheet.blocks[*block].lines[*line];
            let words = text(&*said.preview).font(body(12.0, 400.0)).color(theme.muted).group_color(theme.text);
            let all = message(*block, *line, Some(said), words.truncate(), theme);
            inside(ends).child(all.pt(3.0).pb(4.0))
        }
        Item::Whole(piece) => {
            let said = &sheet.blocks[piece.block].lines[piece.line];
            let words = prose(&said.text[piece.part.clone()], PROSE, theme.soft);
            let words = words.key(self::piece([piece.block, piece.line, piece.part.start]));
            let first = piece.part.start == 0;
            let last = piece.part.end == said.text.len();
            let all = message(piece.block, piece.line, first.then_some(said), words, theme);
            let all = all.pt(if first { 3.0 } else { 0.0 }).pb(if last { 4.0 } else { 0.0 });
            app.marks(HERE, inside(ends).child(all))
        }
        Item::Gone(n) => {
            let gone = &sheet.gone[*n];
            let name = text(gone.name.as_str()).font(body(13.0, 500.0)).color(theme.faint);
            let name = name.strike(0, gone.name.len(), None);
            let words = described(name, "not sent this time", Some(("gone", theme.danger, theme.danger_soft)), theme);
            let line = lined(dot(gone.source, theme), "", words, None, theme).child(el().w(14.0));
            col().w_full().pt(2.0).child(line.hover_fill(theme.hover).hover_motion(QUICK, QUICK))
        }
    }
}

/// Behind a part that is open.
fn opened(theme: &Theme) -> Color {
    rune::oklcha(0.5, 0.02, theme.character.hue, 0.08)
}

/// What a part is called, what it is about and how long it is.
fn head(n: usize, block: &Block, open: bool, theme: &Theme) -> El {
    let role = block.role.map_or("mixed", said_by);
    let name = text(block.name.as_str()).font(body(13.0, 500.0)).color(theme.text);
    let about: Cow<'_, str> = match &block.lines[..] {
        [line] if !block.history => Cow::Borrowed(&line.preview),
        [_] => "1 message".into(),
        lines => format!("{} messages", lines.len()).into(),
    };
    let mark = block.mark.map(|mark| match mark {
        Mark::New => ("new", theme.lore, theme.lore_soft),
        Mark::Edited => ("edited", edited(), rune::oklcha(0.8, 0.1, 70.0, 0.12)),
    });
    let turned = if open { std::f32::consts::PI } else { 0.0 };
    let arrow = icon(&icons::CHEVRON_DOWN, 13.0, theme.faint).rotate(turned).rotate_motion(QUICK);
    let line = lined(dot(block.source, theme), role, described(name, &about, mark, theme), Some(block.tokens), theme)
        .child(el().w(14.0).center().child(arrow))
        .cursor(Cursor::Pointer)
        .label(format!("{}, {} tokens", block.name, block.tokens))
        .expanded(open)
        .on_press(move |app: &mut App, _: &mut Tx| app.inspect.unfold(&[n]));
    let line = if open {
        line.fill(opened(theme)).corners([10.0, 10.0, 0.0, 0.0])
    } else {
        line.hover_fill(theme.hover).hover_motion(QUICK, QUICK)
    };
    col().w_full().child(line)
}

/// A line of the list, with everything in its column.
fn lined(dot: El, role: &str, words: El, tokens: Option<usize>, theme: &Theme) -> El {
    let role = text(role).font(mono(9.5)).color(theme.faint).nowrap();
    let tokens = tokens.map(|tokens| text(grouped(tokens as u64)).font(mono(10.5)).color(theme.muted).nowrap());
    row()
        .w_full()
        .min_h(34.0)
        .items_center()
        .gap(10.0)
        .px(10.0)
        .py(4.0)
        .radius(10.0)
        .child(dot)
        .child(el().w(54.0).child(role))
        .child(words.grow(1.0).min_w(0.0))
        .children(tokens)
}

/// A name, a few words about it, and what happened to it.
fn described(name: El, about: &str, mark: Option<(&'static str, Color, Color)>, theme: &Theme) -> El {
    let mark = mark.map(|(words, ink, back)| {
        let words = text(words).font(mono(9.0)).color(ink).nowrap();
        el().px(6.0).py(1.0).radius(5.0).fill(back).child(words)
    });
    row()
        .items_baseline()
        .gap(8.0)
        // It is cut short for want of room in the line, and never for the words after it.
        .child(el().max_w_frac(0.6).child(name.truncate()))
        .child(text(about).font(body(12.0, 400.0)).color(theme.faint).truncate().shrink())
        .children(mark)
}

/// A message of the chat. Only its first row says whose it is and how long.
fn message(block: usize, n: usize, said: Option<&Line>, words: El, theme: &Theme) -> El {
    let who = said.map(|said| text(&*said.who).font(body(12.0, 500.0)).color(theme.soft).truncate());
    let tokens = said.map(|said| text(grouped(said.tokens as u64)).font(mono(10.0)).color(theme.faint).nowrap());
    row()
        .w_full()
        .items_baseline()
        .gap(10.0)
        .hover_group()
        .cursor(Cursor::Pointer)
        .on_press(move |app: &mut App, _: &mut Tx| app.inspect.sent.turn_message(block, n))
        .child(el().w(64.0).children(who))
        .child(words.grow(1.0).min_w(0.0))
        .child(row().w(40.0).justify_end().children(tokens))
}

fn dropped(count: usize, theme: &Theme) -> El {
    let messages = if count == 1 { "message" } else { "messages" };
    let words = text(format!("{count} older {messages} didn’t fit and weren’t sent"));
    let dash = [0.0, 6.0, 12.0].into_iter().fold(Shape::new(), |shape, left: f32| {
        shape.rounded_rect([left, 0.0, f32::min(3.0, 14.0 - left), 1.0], 0.0, theme.line_strong)
    });
    let dash = el().w(14.0).h(1.0).shape(dash);
    row()
        .w_full()
        .items_center()
        .gap(8.0)
        .pt(8.0)
        .pr(10.0)
        .pb(6.0)
        .pl(28.0)
        .child(dash)
        .child(words.font(body(12.0, 400.0)).color(theme.faint).nowrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_is_cut_where_its_lines_end() {
        let line = "Forty lines of lamp oil and fog, and then some more. ".repeat(4);
        let text = vec![line.as_str(); 20].join("\n");
        let cut = pieces(&text);
        assert!(cut.len() > 3 && cut.iter().all(|part| part.len() <= PIECE + PIECE / 2), "{cut:?}");
        assert_eq!(cut.iter().map(|part| &text[part.clone()]).collect::<Vec<_>>().join("\n"), text);

        // Without any, between two words, and in the middle of one that never ends.
        let words = "灯台 ".repeat(1200);
        let cut = pieces(&words);
        assert_eq!(cut.iter().map(|part| &words[part.clone()]).collect::<String>(), words);
        let word = "é".repeat(3000);
        assert_eq!(pieces(&word).iter().map(|part| &word[part.clone()]).collect::<String>(), word);
        assert_eq!(pieces("").len(), 1, "it is a row even so");
    }
}
