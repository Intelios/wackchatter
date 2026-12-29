//! A text's blocks, spaced the way 3.x's page spaced them: a message's, and what is on a card.
//!
//! In a page the room between two blocks isn't added up: it is the larger of what each asks for,
//! and what the first thing in a quote or a list asks for above it counts for the whole of it.

use std::cell::Cell;

use rune::text::{InlineAlign, InlineBox};
use rune::{Beat, Color, El, Family, Sequence, TextStyle, col, el, row, text};
use wackchatter_story::markdown::{Block, Item, List, Words};

use super::words::{Pen, Voice, draw, selectable, widths};
use crate::icons::{self, icon};
use crate::island::Marks;
use crate::theme::Theme;

/// What a message is written in.
pub const PROSE: TextStyle = TextStyle { line_height: 26.88, ..TextStyle::new(16.0, 400.0) };
/// How large a table and code are beside what is around them.
const SMALLER: f32 = 13.0 / PROSE.size;

/// Beside a quote: its bar and the room after that.
const QUOTE: f32 = 12.0;
const QUOTE_BAR: f32 = 2.0;
const CODE_PAD: f32 = 12.0;
/// Room in a table's cell, beside the text and above and below it.
const CELL: [f32; 2] = [8.0, 4.0];

/// What the name of each of a message's texts starts with.
pub const MESSAGE: char = 't';

/// How much room blocks ask for above them and below.
#[derive(Clone, Copy, Debug)]
struct Rooms {
    /// Under a paragraph, and whether that is so under the last one too.
    paragraph: f32,
    always: bool,
    /// For a list on its own, and for one inside another.
    list: [f32; 2],
    inner: [f32; 2],
    quote: [f32; 2],
    /// How far in a list's text begins.
    indent: f32,
    /// In place of all that, there is this much between any two, and nothing between what is in them.
    even: Option<f32>,
}

/// What some blocks come after.
#[derive(Clone, Copy, Debug)]
pub enum After<'b> {
    /// Something that isn't part of the text, and leaves this much room.
    Else(f32),
    Block(&'b Block),
}

/// How blocks are drawn.
#[derive(Clone, Copy)]
pub struct Setting<'a> {
    pub pen: Pen<'a>,
    rooms: Rooms,
    /// What text is in unless it is something special.
    prose: TextStyle,
    pub color: Color,
    /// More is still coming at the end of it.
    pub growing: bool,
    /// What somebody looks for in it.
    pub marks: Marks<'a>,
    /// Texts drawn so far. Each is named after its number, so that copying knows which one it is in.
    texts: &'a Cell<usize>,
    name: char,
}

impl<'a> Setting<'a> {
    pub fn message(theme: &'a Theme, voice: &'a Voice, texts: &'a Cell<usize>) -> Self {
        Self {
            pen: Pen { theme, voice, strong: 700.0 },
            rooms: Rooms {
                // The rule that takes it from the last one was the weaker of two.
                paragraph: 11.2,
                always: true,
                list: [16.0, 16.0],
                inner: [0.0, 0.0],
                quote: [0.0, QUOTE],
                indent: 40.0,
                even: None,
            },
            prose: PROSE,
            color: theme.soft,
            growing: false,
            marks: Marks::default(),
            texts,
            name: MESSAGE,
        }
    }

    /// Reasoning takes up less room.
    pub fn reasoning(theme: &'a Theme, voice: &'a Voice, texts: &'a Cell<usize>) -> Self {
        let message = Self::message(theme, voice, texts);
        let rooms = Rooms { indent: 18.0, list: [0.0, 8.0], inner: [0.0, 8.0], ..message.rooms };
        Self { pen: Pen { strong: 600.0, ..message.pen }, rooms, name: 'r', ..message }
    }

    /// Something off a card, in letters this large with lines this far apart.
    pub fn card(theme: &'a Theme, size: f32, leading: f32, texts: &'a Cell<usize>) -> Self {
        let message = Self::message(theme, &Voice::Plain, texts);
        let rooms = Rooms {
            paragraph: 8.0,
            always: false,
            list: [0.0, 8.0],
            inner: [0.0, 8.0],
            quote: [size, size],
            ..message.rooms
        };
        let prose = TextStyle { line_height: size * leading, ..TextStyle::new(size, 400.0) };
        Self { rooms, prose, name: 'c', ..message }
    }

    /// What a model wrote in the Arena, in letters this large. Speech is as plain as the rest there: whose
    /// character it is has nothing to do with how good it is.
    pub fn reply(theme: &'a Theme, size: f32, texts: &'a Cell<usize>) -> Self {
        let message = Self::message(theme, &Voice::Plain, texts);
        let prose = TextStyle { line_height: size * 1.7, ..TextStyle::new(size, 400.0) };
        Self { rooms: Rooms { paragraph: 0.8 * size, ..message.rooms }, prose, ..message }
    }

    /// The same with this much between any two blocks, whatever they are.
    pub fn even(self, room: f32) -> Self {
        Self { rooms: Rooms { even: Some(room), ..self.rooms }, ..self }
    }

    /// For one of several blocks. Only the last of them grows.
    fn part(self, last: bool) -> Self {
        Self { growing: self.growing && last, ..self }
    }

    /// Gives the next text its name, and marks what is looked for in it.
    fn next(&self, text: El) -> El {
        let n = self.texts.replace(self.texts.get() + 1);
        let marks = self.marks.of(n, self.pen.theme);
        let text = text.key(format!("{}{n}", self.name));
        if marks.is_empty() { text } else { text.text_highlights(marks) }
    }

    /// The room a block asks for above and below it, `deep` inside this many lists. The first of a
    /// message asks for none above it, and the last for none below: whatever `own` room it has is
    /// left out.
    fn room(&self, block: &Block, deep: usize, own: [bool; 2]) -> [f32; 2] {
        let (rooms, size) = (&self.rooms, self.prose.size);
        if rooms.even.is_some() {
            return [0.0; 2];
        }
        let of = |blocks: &[Block], deep: usize| {
            let room = |block: Option<&Block>| block.map_or([0.0; 2], |block| self.room(block, deep, [true; 2]));
            [room(blocks.first())[0], room(blocks.last())[1]]
        };
        let (asks, within) = match block {
            Block::Paragraph(_) if rooms.always => return [0.0, rooms.paragraph],
            Block::Paragraph(_) => ([0.0, rooms.paragraph], [0.0; 2]),
            Block::Line(_) | Block::Table(_) | Block::Heading(..=4, _) => ([0.0; 2], [0.0; 2]),
            Block::Heading(5, _) => ([1.3861 * size; 2], [0.0; 2]),
            Block::Heading(..) => ([1.5611 * size; 2], [0.0; 2]),
            Block::Code(_) => ([size; 2], [0.0; 2]),
            Block::Rule => ([size / 2.0; 2], [0.0; 2]),
            Block::Quote(blocks) => (rooms.quote, of(blocks, deep)),
            Block::List(list) => {
                let asks = if deep == 0 { rooms.list } else { rooms.inner };
                let item = |item: Option<&Item>| item.map_or([0.0; 2], |item| of(&item.blocks, deep + 1));
                (asks, [item(list.items.first())[0], item(list.items.last())[1]])
            }
        };
        std::array::from_fn(|side| within[side].max(if own[side] { asks[side] } else { 0.0 }))
    }

    /// The room under the last block of a message.
    pub fn after(&self, last: &Block) -> f32 {
        self.room(last, 0, [true, false])[1]
    }

    /// Draws part of a text: the blocks after something, down to its end if they are the `last`.
    pub fn draw(&self, blocks: &[Block], after: After<'_>, last: bool, width: f32) -> Vec<El> {
        let (mut above, mut top) = match after {
            After::Else(room) => (room, true),
            After::Block(block) => (self.room(block, 0, [true; 2])[1], false),
        };
        let mut drawn = Vec::with_capacity(blocks.len());
        for (n, block) in blocks.iter().enumerate() {
            let last = last && n + 1 == blocks.len();
            let [asks, below] = self.room(block, 0, [!top, !last]);
            drawn.push(self.part(last).block(block, 0, width).mt(asks.max(above)));
            (above, top) = (self.rooms.even.unwrap_or(below), false);
        }
        if last && self.growing && blocks.is_empty() {
            drawn.push(self.text(&Words::default(), self.prose).mt(above));
        }
        drawn
    }

    /// Blocks inside another. What the first and the last ask for is around that one, not in it.
    fn inside(&self, blocks: &[Block], deep: usize, width: f32) -> Vec<El> {
        let mut above = None;
        let mut drawn = Vec::with_capacity(blocks.len());
        for (n, block) in blocks.iter().enumerate() {
            let [asks, below] = self.room(block, deep, [true; 2]);
            let this = self.part(n + 1 == blocks.len());
            drawn.push(this.block(block, deep, width).mt(above.map_or(0.0, |above| asks.max(above))));
            above = Some(below);
        }
        drawn
    }

    fn block(&self, block: &Block, deep: usize, width: f32) -> El {
        match block {
            Block::Paragraph(words) => self.text(words, self.prose).copy_breaks(2, 2),
            Block::Line(words) => self.text(words, self.prose),
            Block::Heading(depth, words) => self.text(words, heading(*depth, self.prose)).copy_breaks(2, 2),
            Block::Code(code) => self.code(code),
            Block::Quote(blocks) => {
                let quote = Self { color: self.pen.theme.muted, ..*self };
                col()
                    .w_full()
                    .pl(QUOTE_BAR + QUOTE)
                    .border_sides([0.0, 0.0, 0.0, QUOTE_BAR], self.pen.theme.line_strong)
                    .children(quote.inside(blocks, deep, width - QUOTE_BAR - QUOTE))
            }
            Block::List(list) => self.list(list, deep, width),
            Block::Table(rows) => self.table(rows, width),
            Block::Rule => {
                /// What Chrome makes of an inset grey line.
                const LINE: [u32; 2] = [0x9a_9a_9a, 0xee_ee_ee];
                col().w_full().children(LINE.map(|color| el().w_full().h(1.0).fill(Color::srgb(color))))
            }
        }
    }

    fn text(&self, words: &Words, style: TextStyle) -> El {
        self.next(self.end(draw(words, style, self.color, self.pen), words.text.len(), style)).w_full()
    }

    /// Puts a blinking caret behind text that is still growing.
    fn end(&self, text: El, length: usize, style: TextStyle) -> El {
        const WIDE: f32 = 2.0;
        const SECOND: &[Beat] =
            &[Beat::new(0.0), Beat::new(0.499), Beat::new(0.5).opacity(0.0), Beat::new(1.0).opacity(0.0)];
        if !self.growing {
            return text;
        }
        let blink = Sequence::new(SECOND).repeating().fps(10.0);
        let caret = el().w(WIDE).h(style.size).fill(self.pen.theme.accent).sequence(blink);
        // Half of it is the room before it.
        let room = InlineBox::new(2.0 * WIDE, style.size).align(InlineAlign::TextBottom);
        text.inline(length, room, row().justify_end().child(caret))
    }

    fn code(&self, code: &str) -> El {
        let theme = self.pen.theme;
        let length = code.len();
        let style = TextStyle { family: Family::Mono, size: self.prose.size * SMALLER, ..self.prose };
        let code = text(code).font(style).color(self.color).nowrap().by_line();
        let code = self.end(code, length, style);
        col()
            .w_full()
            .radius(10.0)
            .clip_rounded(10.0)
            .fill(theme.code_block)
            .border(1.0, theme.line)
            .border_layout()
            .child(
                col()
                    .w_full()
                    .scroll_x()
                    .child(col().px(CODE_PAD).py(CODE_PAD).child(self.next(selectable(code, theme)).copy_breaks(2, 2))),
            )
    }

    fn list(&self, list: &List, deep: usize, width: f32) -> El {
        let mut above = None;
        let items = list.items.iter().enumerate().map(|(n, item)| {
            let inside = |block: Option<&Block>| block.map_or([0.0; 2], |block| self.room(block, deep + 1, [true; 2]));
            let asks = inside(item.blocks.first())[0];
            let gap = above.map_or(0.0, |above: f32| above.max(asks));
            above = Some(inside(item.blocks.last())[1]);
            let number = list.from.map(|from| from.saturating_add(n as u32));
            self.part(n + 1 == list.items.len()).item(item, number, deep, width).mt(gap)
        });
        col().w_full().children(items.collect::<Vec<_>>())
    }

    fn item(&self, item: &Item, number: Option<u32>, deep: usize, width: f32) -> El {
        // How far left of the text a mark's middle is, and how far down the line.
        let (size, leading) = (self.prose.size, self.prose.line_height);
        let place = [0.906 * size, leading / 2.0 + 0.091 * size];
        // The hollow one has its line around it, not in it.
        let across = if deep == 1 { 6.0 } else { 5.0 };
        let indent = self.rooms.indent;
        let mark = match number {
            Some(number) => {
                // The space after it is part of it, and a long one runs out to the left.
                const SPARE: f32 = 80.0;
                let number = text(format!("{number}.\u{a0}")).font(tabular(self.prose)).color(self.color).nowrap();
                row().absolute(-SPARE, 0.0).w(SPARE + indent).justify_end().child(number)
            }
            None => {
                let mark = el().size(across, across);
                let mark = match deep {
                    0 => mark.radius(across / 2.0).fill(self.color),
                    1 => mark.radius(across / 2.0).border(1.0, self.color),
                    _ => mark.fill(self.color),
                };
                mark.absolute(indent - place[0] - across / 2.0, place[1] - across / 2.0)
            }
        };
        let mut blocks = self.inside(&item.blocks, deep + 1, width - indent);
        let mut boxed = None;
        if let Some(ticked) = item.ticked {
            boxed = Some(tick(ticked).absolute(indent + 4.0, (leading - 14.88) / 2.0));
            if let Some(Block::Line(_) | Block::Paragraph(_)) = item.blocks.first()
                && let Some(first) = blocks.first_mut()
            {
                // The box, the room beside it, and a space.
                first.set_text_indent(24.2);
            }
        }
        col().w_full().min_h(leading).pl(indent).child(mark).children(boxed).children(blocks)
    }

    fn table(&self, rows: &[Vec<Words>], width: f32) -> El {
        let theme = self.pen.theme;
        let [size, line_height] = [self.prose.size, self.prose.line_height].map(|full| full * SMALLER);
        let plain = TextStyle { line_height, ..TextStyle::new(size, 400.0) };
        let style = |row: usize| if row == 0 { TextStyle { weight: 700.0, ..plain } } else { plain };
        let columns = rows.first().map_or(0, Vec::len);
        let wanted: Vec<(f32, f32)> = (0..columns)
            .map(|column| {
                let cells =
                    rows.iter().enumerate().filter_map(|(n, row)| Some(widths(row.get(column)?, style(n), self.pen)));
                cells.fold((0.0, 0.0), |most, cell| (f32::max(most.0, cell.0), f32::max(most.1, cell.1)))
            })
            .collect();
        // Beside the text of a cell are its padding and the line after it, and one line is before them all.
        let beside = 2.0 * CELL[0] + 1.0;
        let columns = share(&wanted, width - 1.0 - beside * columns as f32);
        let mut table = col().w_fit().border_sides([1.0, 0.0, 0.0, 1.0], theme.line).pl(1.0).pt(1.0);
        for (n, cells) in rows.iter().enumerate() {
            let mut line = row().items_stretch();
            for (column, (words, width)) in cells.iter().zip(&columns).enumerate() {
                let this = self.part(n + 1 == rows.len() && column + 1 == cells.len());
                let written = draw(words, style(n), self.color, self.pen);
                let words = self.next(this.end(written, words.text.len(), style(n))).w(*width);
                line = line.child(
                    col()
                        .justify_center()
                        .pl(CELL[0])
                        .pr(CELL[0] + 1.0)
                        .pt(CELL[1])
                        .pb(CELL[1] + 1.0)
                        .border_sides([0.0, 1.0, 1.0, 0.0], theme.line)
                        .child(words),
                );
            }
            table = table.child(line);
        }
        table
    }
}

/// A web page's headings over text like this, as far as 3.x left them alone.
fn heading(depth: u8, prose: TextStyle) -> TextStyle {
    let leading = prose.line_height / prose.size;
    let (size, weight, leading) = match depth {
        1 => (2.0, 600.0, 1.3),
        2 => (1.5, 600.0, 1.3),
        3 => (1.17, 600.0, 1.3),
        4 => (1.0, 600.0, 1.3),
        5 => (0.83, 700.0, leading),
        _ => (0.67, 700.0, leading),
    };
    let size = size * prose.size;
    TextStyle { line_height: size * leading, ..TextStyle::new(size, weight) }
}

/// Numbers as wide as each other, so that they line up.
const fn tabular(style: TextStyle) -> TextStyle {
    TextStyle { features: "'tnum' 1", ..style }
}

/// How wide each column of a table is, from how wide its text would like to be and has to be.
fn share(wanted: &[(f32, f32)], room: f32) -> Vec<f32> {
    let (most, least) = wanted.iter().fold((0.0, 0.0), |sum, column| (sum.0 + column.0, sum.1 + column.1));
    if most <= room {
        // Rounded up, or a cell might wrap for a hundredth of a point.
        return wanted.iter().map(|(most, _)| (most * 8.0).ceil() / 8.0).collect();
    }
    if least >= room {
        // Not even their longest words fit, so those break.
        return wanted.iter().map(|(_, column)| column * room.max(0.0) / least).collect();
    }
    let spare = (room - least) / (most - least);
    wanted.iter().map(|(most, least)| least + (most - least) * spare).collect()
}

/// A browser's box to tick, in the greys of one that can't be.
fn tick(ticked: bool) -> El {
    let (edge, back, sign) = (Color::srgb(0x6b_6b_6b), Color::srgb(0x3b_3b_3b), Color::srgb(0x3b_3b_3b));
    let place = el().size(13.0, 13.0).radius(2.5);
    if ticked {
        place.fill(edge).center().child(icon(&icons::TICK, 13.0, sign))
    } else {
        place.fill(back).border(1.0, edge)
    }
}
