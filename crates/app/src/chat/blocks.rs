//! A message's blocks, spaced the way 3.x's page spaced them.
//!
//! In a page the room between two blocks isn't added up: it is the larger of what each asks for,
//! and what the first thing in a quote or a list asks for above it counts for the whole of it.

use std::cell::Cell;

use rune::text::{InlineAlign, InlineBox};
use rune::{Beat, Color, El, Family, Sequence, TextStyle, col, el, row, text};
use wackchatter_story::markdown::{Block, Item, List, Words};

use super::words::{Pen, Voice, draw, selectable, widths};
use crate::icons::{self, icon};
use crate::theme::Theme;

/// What a message is written in.
pub const PROSE: TextStyle = TextStyle { line_height: 26.88, ..TextStyle::new(16.0, 400.0) };
const TABLE: TextStyle = TextStyle { line_height: 21.84, ..TextStyle::new(13.0, 400.0) };
const PREFORMATTED: TextStyle =
    TextStyle { family: Family::Mono, line_height: PROSE.line_height, ..TextStyle::new(13.0, 400.0) };

/// Under a paragraph, even the last.
const PARAGRAPH: f32 = 11.2;
/// Under a quote, and beside it: its bar and the room after that.
const QUOTE: f32 = 12.0;
const QUOTE_BAR: f32 = 2.0;
const CODE: f32 = 16.0;
const CODE_PAD: f32 = 12.0;
const RULE: f32 = 8.0;
/// Room in a table's cell, beside the text and above and below it.
const CELL: [f32; 2] = [8.0, 4.0];

/// What the name of each of a message's texts starts with.
pub const MESSAGE: char = 't';

/// How lists are set.
#[derive(Clone, Copy, Debug)]
pub struct Lists {
    indent: f32,
    /// Room above and below, for one on its own and for one inside another.
    around: [f32; 2],
    inside: [f32; 2],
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
    pub lists: Lists,
    /// What text is in unless it is something special.
    pub color: Color,
    /// More is still coming at the end of it.
    pub growing: bool,
    /// Texts drawn so far. Each is named after its number, so that copying knows which one it is in.
    texts: &'a Cell<usize>,
    name: char,
}

impl<'a> Setting<'a> {
    pub fn message(theme: &'a Theme, voice: &'a Voice, texts: &'a Cell<usize>) -> Self {
        Self {
            pen: Pen { theme, voice, strong: 700.0 },
            lists: Lists { indent: 40.0, around: [16.0, 16.0], inside: [0.0, 0.0] },
            color: theme.soft,
            growing: false,
            texts,
            name: MESSAGE,
        }
    }

    /// Reasoning takes up less room.
    pub fn reasoning(theme: &'a Theme, voice: &'a Voice, texts: &'a Cell<usize>) -> Self {
        Self {
            pen: Pen { theme, voice, strong: 600.0 },
            lists: Lists { indent: 18.0, around: [0.0, 8.0], inside: [0.0, 8.0] },
            color: theme.soft,
            growing: false,
            texts,
            name: 'r',
        }
    }

    /// For one of several blocks. Only the last of them grows.
    fn part(self, last: bool) -> Self {
        Self { growing: self.growing && last, ..self }
    }

    fn name(&self) -> String {
        let n = self.texts.replace(self.texts.get() + 1);
        format!("{}{n}", self.name)
    }

    /// The room a block asks for above and below it, `deep` inside this many lists. The first of a
    /// message asks for none above it, and the last for none below: whatever `own` room it has is
    /// left out.
    fn room(&self, block: &Block, deep: usize, own: [bool; 2]) -> [f32; 2] {
        let of = |blocks: &[Block], deep: usize| {
            let room = |block: Option<&Block>| block.map_or([0.0; 2], |block| self.room(block, deep, [true; 2]));
            [room(blocks.first())[0], room(blocks.last())[1]]
        };
        let (asks, within) = match block {
            // A last paragraph keeps its room: 3.x's rule for it was the stronger one.
            Block::Paragraph(_) => return [0.0, PARAGRAPH],
            Block::Line(_) | Block::Table(_) | Block::Heading(..=4, _) => ([0.0; 2], [0.0; 2]),
            Block::Heading(5, _) => ([22.18; 2], [0.0; 2]),
            Block::Heading(..) => ([24.98; 2], [0.0; 2]),
            Block::Code(_) => ([CODE; 2], [0.0; 2]),
            Block::Rule => ([RULE; 2], [0.0; 2]),
            Block::Quote(blocks) => ([0.0, QUOTE], of(blocks, deep)),
            Block::List(list) => {
                let asks = if deep == 0 { self.lists.around } else { self.lists.inside };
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
            (above, top) = (below, false);
        }
        if last && self.growing && blocks.is_empty() {
            drawn.push(self.text(&Words::default(), PROSE).mt(above));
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
            Block::Paragraph(words) => self.text(words, PROSE).copy_breaks(2, 2),
            Block::Line(words) => self.text(words, PROSE),
            Block::Heading(depth, words) => self.text(words, heading(*depth)).copy_breaks(2, 2),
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
        self.end(draw(words, style, self.color, self.pen), words.text.len(), style).key(self.name()).w_full()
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
        let code = text(code).font(PREFORMATTED).color(self.color).nowrap().by_line();
        let code = self.end(code, length, PREFORMATTED);
        col()
            .w_full()
            .radius(10.0)
            .clip_rounded(10.0)
            .fill(theme.code_block)
            .border(1.0, theme.line)
            .border_layout()
            .child(col().w_full().scroll_x().child(
                col().px(CODE_PAD).py(CODE_PAD).child(selectable(code, theme).key(self.name()).copy_breaks(2, 2)),
            ))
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
        /// How far left of the text a mark's middle is, and how far down the line.
        const MARK: [f32; 2] = [14.5, 14.9];
        // The hollow one has its line around it, not in it.
        let across = if deep == 1 { 6.0 } else { 5.0 };
        let indent = self.lists.indent;
        let mark = match number {
            Some(number) => {
                // The space after it is part of it, and a long one runs out to the left.
                const SPARE: f32 = 80.0;
                let number = text(format!("{number}.\u{a0}")).font(tabular(PROSE)).color(self.color).nowrap();
                row().absolute(-SPARE, 0.0).w(SPARE + indent).justify_end().child(number)
            }
            None => {
                let mark = el().size(across, across);
                let mark = match deep {
                    0 => mark.radius(across / 2.0).fill(self.color),
                    1 => mark.radius(across / 2.0).border(1.0, self.color),
                    _ => mark.fill(self.color),
                };
                mark.absolute(indent - MARK[0] - across / 2.0, MARK[1] - across / 2.0)
            }
        };
        let mut blocks = self.inside(&item.blocks, deep + 1, width - indent);
        let mut boxed = None;
        if let Some(ticked) = item.ticked {
            boxed = Some(tick(ticked).absolute(indent + 4.0, 6.0));
            if let Some(Block::Line(_) | Block::Paragraph(_)) = item.blocks.first()
                && let Some(first) = blocks.first_mut()
            {
                // The box, the room beside it, and a space.
                first.set_text_indent(24.2);
            }
        }
        col().w_full().min_h(PROSE.line_height).pl(indent).child(mark).children(boxed).children(blocks)
    }

    fn table(&self, rows: &[Vec<Words>], width: f32) -> El {
        let theme = self.pen.theme;
        let style = |row: usize| if row == 0 { TextStyle { weight: 700.0, ..TABLE } } else { TABLE };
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
                let words = this.end(written, words.text.len(), style(n)).key(self.name()).w(*width);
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

/// A web page's headings, as far as 3.x left them alone.
const fn heading(depth: u8) -> TextStyle {
    let (size, weight, leading) = match depth {
        1 => (32.0, 600.0, 1.3),
        2 => (24.0, 600.0, 1.3),
        3 => (18.72, 600.0, 1.3),
        4 => (16.0, 600.0, 1.3),
        5 => (13.28, 700.0, 1.68),
        _ => (10.72, 700.0, 1.68),
    };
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
