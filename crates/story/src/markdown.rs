//! A message's markdown, read into blocks that are ready to draw.
//!
//! The parser gives a tree. The rest is what 3.x and the browser made of it: a single line break
//! counts, HTML is only text, spaces in a row are one, and speech has a colour of its own.

mod arriving;

use std::fmt::Write;
use std::ops::Range;

use comrak::nodes::{ListType, Node, NodeValue};
use comrak::{Arena, Options, parse_document};

pub use self::arriving::read_arriving;
use crate::dialogue;

/// Nothing sensible goes deeper, and walking down a message made of a million `>` would crash.
const DEEPEST: usize = 40;

/// A part of a message that stands on its own.
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Paragraph(Words),
    /// Words without a paragraph's room around them: in a list whose items stand close together,
    /// and HTML.
    Line(Words),
    /// How deep it is, from 1 to 6.
    Heading(u8, Words),
    /// Exactly as it was written.
    Code(String),
    Quote(Vec<Block>),
    List(List),
    /// Rows of cells, as many in each. The first is the head.
    Table(Vec<Vec<Words>>),
    Rule,
}

#[derive(Clone, Debug, PartialEq)]
pub struct List {
    /// The first item's number, if they have them.
    pub from: Option<u32>,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// Whether its box is ticked, if it has one.
    pub ticked: Option<bool>,
    pub blocks: Vec<Block>,
}

/// Every text in these blocks, in the order they are read, which is the order they are drawn in.
pub fn texts(blocks: &[Block]) -> Vec<&str> {
    fn gather<'b>(blocks: &'b [Block], all: &mut Vec<&'b str>) {
        for block in blocks {
            match block {
                Block::Paragraph(words) | Block::Line(words) | Block::Heading(_, words) => all.push(&words.text),
                Block::Code(code) => all.push(code),
                Block::Quote(blocks) => gather(blocks, all),
                Block::List(list) => list.items.iter().for_each(|item| gather(&item.blocks, all)),
                Block::Table(rows) => all.extend(rows.iter().flatten().map(|cell| cell.text.as_str())),
                Block::Rule => {}
            }
        }
    }
    let mut all = Vec::new();
    gather(blocks, &mut all);
    all
}

/// Text, and what is special about parts of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Words {
    pub text: String,
    /// In order and never overlapping. What none of them covers looks like nothing in particular.
    pub runs: Vec<Run>,
    /// Whole quotes, whatever else is going on inside them.
    pub speech: Vec<Range<usize>>,
    pub links: Vec<Link>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub range: Range<usize>,
    pub look: Look,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub range: Range<usize>,
    /// Empty when it is nowhere a link in a chat should lead.
    pub url: String,
}

/// How a run of text looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub ink: Ink,
    pub strong: bool,
    pub slanted: bool,
    pub struck: bool,
    pub code: bool,
}

/// What a run gets its colour from: the innermost thing around it that has one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ink {
    /// Whatever it is in.
    #[default]
    Inherit,
    Emphasis,
    Strong,
    Link,
    Code,
    Speech,
}

fn options() -> Options<'static> {
    let mut options = Options::default();
    options.extension.strikethrough = true;
    options.extension.table = true;
    options.extension.autolink = true;
    options.extension.tasklist = true;
    options
}

/// Where something in a text is made special, with the marks that say so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Emphasis,
    Strong,
    Heading,
    Code,
}

/// What a message would make of a text, laid over it as it is written. Something inside another comes
/// after that.
pub fn marks(text: &str) -> Vec<(Range<usize>, Mark)> {
    let mut starts = vec![0];
    for (at, letter) in text.bytes().enumerate() {
        let is_end = letter == b'\n' || letter == b'\r' && text.as_bytes().get(at + 1) != Some(&b'\n');
        if is_end {
            starts.push(at + 1);
        }
    }
    let at = |line: usize, column: usize| Some(starts.get(line.checked_sub(1)?)? + column);
    let arena = Arena::new();
    let mut marks = Vec::new();
    for node in parse_document(&arena, text, &options()).descendants() {
        let data = node.data();
        let mark = match &data.value {
            NodeValue::Emph => Mark::Emphasis,
            NodeValue::Strong => Mark::Strong,
            NodeValue::Heading(_) => Mark::Heading,
            NodeValue::Code(_) | NodeValue::CodeBlock(_) => Mark::Code,
            _ => continue,
        };
        // Columns are counted from 1, and the last one is still a part of it.
        let (from, to) = (data.sourcepos.start, data.sourcepos.end);
        let range = at(from.line, from.column.saturating_sub(1)).zip(at(to.line, to.column));
        let range = range.map(|(from, to)| from..to.min(text.len()));
        marks.extend(
            range.filter(|range| text.get(range.clone()).is_some_and(|it| !it.is_empty())).map(|at| (at, mark)),
        );
    }
    marks
}

/// Reads a message.
pub fn read(text: &str) -> Vec<Block> {
    let arena = Arena::new();
    // Code would keep half of a Windows line ending.
    blocks(parse_document(&arena, &text.replace("\r\n", "\n"), &options()), false, 0)
}

/// What is in a node. `close` is for an item of a list whose items stand close together: its words
/// aren't paragraphs.
fn blocks(inside: Node, close: bool, deep: usize) -> Vec<Block> {
    let mut blocks = Vec::new();
    // Nothing sets HTML apart from the words beside it, so a browser runs them together.
    let mut line = Writer::default();
    for node in inside.children() {
        match &node.data().value {
            NodeValue::HtmlBlock(html) => {
                line.space();
                line.tag(&html.literal, Look::default());
            }
            NodeValue::Paragraph if close => {
                line.space();
                write(&mut line, node, Look::default(), 0);
            }
            value => {
                if let Some(block) = block(node, value, deep + 1) {
                    blocks.extend(std::mem::take(&mut line).finish_line());
                    blocks.push(block);
                }
            }
        }
    }
    blocks.extend(line.finish_line());
    blocks
}

fn block(node: Node, value: &NodeValue, deep: usize) -> Option<Block> {
    Some(match value {
        NodeValue::Paragraph => Block::Paragraph(words(node)),
        NodeValue::Heading(heading) => Block::Heading(heading.level, words(node)),
        NodeValue::CodeBlock(code) => Block::Code(code.literal.strip_suffix('\n').unwrap_or(&code.literal).to_owned()),
        NodeValue::ThematicBreak => Block::Rule,
        NodeValue::BlockQuote | NodeValue::List(_) if deep > DEEPEST => Block::Line(everything(node)),
        NodeValue::BlockQuote => Block::Quote(blocks(node, false, deep)),
        NodeValue::List(list) => {
            let items = node.children().map(|item| Item {
                ticked: match &item.data().value {
                    NodeValue::TaskItem(task) => Some(task.symbol.is_some()),
                    _ => None,
                },
                blocks: blocks(item, list.tight, deep),
            });
            let numbered = list.list_type == ListType::Ordered;
            Block::List(List { from: numbered.then_some(list.start as u32), items: items.collect() })
        }
        NodeValue::Table(table) => {
            let rows = node.children().map(|row| {
                let mut cells: Vec<Words> = row.children().take(table.num_columns).map(words).collect();
                cells.resize_with(table.num_columns, Words::default);
                cells
            });
            Block::Table(rows.collect())
        }
        _ => return None,
    })
}

fn words(node: Node) -> Words {
    let mut writer = Writer::default();
    write(&mut writer, node, Look::default(), 0);
    writer.finish()
}

/// All the text there is in a node, however deep, looking like nothing in particular.
fn everything(node: Node) -> Words {
    let mut writer = Writer::default();
    for node in node.descendants() {
        match &node.data().value {
            NodeValue::Text(text) => writer.text(text, Look::default()),
            NodeValue::Code(code) => writer.text(&code.literal, Look::default()),
            NodeValue::CodeBlock(code) => writer.tag(&code.literal, Look::default()),
            NodeValue::HtmlInline(html) => writer.tag(html, Look::default()),
            NodeValue::HtmlBlock(html) => writer.tag(&html.literal, Look::default()),
            NodeValue::SoftBreak | NodeValue::LineBreak | NodeValue::Paragraph => writer.space(),
            _ => {}
        }
    }
    writer.finish()
}

fn write(writer: &mut Writer, inside: Node, look: Look, deep: usize) {
    let within = |writer: &mut Writer, node: Node, look: Look| {
        if deep < DEEPEST {
            write(writer, node, look, deep + 1);
        } else {
            writer.text(&everything(node).text, look);
        }
    };
    for node in inside.children() {
        match &node.data().value {
            NodeValue::Text(text) => writer.text(text, look),
            NodeValue::HtmlInline(html) => writer.tag(html, look),
            NodeValue::SoftBreak | NodeValue::LineBreak => writer.line_break(),
            NodeValue::Code(code) => writer.code(&code.literal, look),
            NodeValue::Emph => within(writer, node, Look { slanted: true, ink: Ink::Emphasis, ..look }),
            NodeValue::Strong => within(writer, node, Look { strong: true, ink: Ink::Strong, ..look }),
            NodeValue::Strikethrough => within(writer, node, Look { struck: true, ..look }),
            NodeValue::Link(link) => {
                let start = writer.text.len();
                within(writer, node, Look { ink: Ink::Link, ..look });
                writer.link(start, &link.url);
            }
            // There are no pictures in a message yet, so what one is called leads to it.
            NodeValue::Image(link) => {
                let start = writer.text.len();
                let name = everything(node).text;
                writer.tag(if name.is_empty() { &link.url } else { &name }, Look { ink: Ink::Link, ..look });
                writer.link(start, &link.url);
            }
            _ => {}
        }
    }
}

/// What a piece of a line is. Only text can be speech: code has a colour of its own whoever says
/// it, and nobody says a tag or what a picture is called.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Code,
    Tag,
}

struct Piece {
    run: Run,
    kind: Kind,
}

/// Puts text together as a browser would set it.
#[derive(Default)]
struct Writer {
    text: String,
    /// All of the text, special or not.
    pieces: Vec<Piece>,
    links: Vec<Link>,
}

impl Writer {
    fn text(&mut self, text: &str, look: Look) {
        self.set(text, look, Kind::Text);
    }

    fn tag(&mut self, text: &str, look: Look) {
        self.set(text, look, Kind::Tag);
    }

    /// A browser shows spaces in a row as one, and none at either end of a line.
    fn set(&mut self, text: &str, look: Look, kind: Kind) {
        for letter in text.chars() {
            match letter {
                ' ' | '\t' | '\n' | '\r' | '\u{c}' => {
                    if !self.text.is_empty() && !self.text.ends_with('\n') && !self.ends_in_space() {
                        self.push(" ", look, kind);
                    }
                }
                other => self.push(other.encode_utf8(&mut [0; 4]), look, kind),
            }
        }
    }

    /// Code keeps its spaces.
    fn code(&mut self, text: &str, look: Look) {
        self.push(text, Look { code: true, ink: Ink::Code, ..look }, Kind::Code);
    }

    fn space(&mut self) {
        self.text(" ", Look::default());
    }

    fn line_break(&mut self) {
        self.trim();
        self.push("\n", Look::default(), Kind::Text);
    }

    fn link(&mut self, start: usize, url: &str) {
        let end = self.text.len();
        if start < end {
            self.links.push(Link { range: start..end, url: address(url) });
        }
    }

    fn push(&mut self, text: &str, look: Look, kind: Kind) {
        let start = self.text.len();
        self.text.push_str(text);
        let end = self.text.len();
        match self.pieces.last_mut() {
            Some(last) if last.run.look == look && last.kind == kind => last.run.range.end = end,
            _ if start < end => self.pieces.push(Piece { run: Run { range: start..end, look }, kind }),
            _ => {}
        }
    }

    /// Whether the last thing written is a space that another would add nothing to.
    fn ends_in_space(&self) -> bool {
        self.text.ends_with(' ') && self.pieces.last().is_some_and(|last| last.kind != Kind::Code)
    }

    fn trim(&mut self) {
        if !self.ends_in_space() {
            return;
        }
        self.text.pop();
        let end = self.text.len();
        let shorten = |range: &mut Range<usize>| {
            range.end = range.end.min(end);
            range.start < range.end
        };
        self.pieces.retain_mut(|piece| shorten(&mut piece.run.range));
        self.links.retain_mut(|link| shorten(&mut link.range));
    }

    fn finish_line(self) -> Option<Block> {
        let words = self.finish();
        (!words.text.is_empty()).then_some(Block::Line(words))
    }

    fn finish(mut self) -> Words {
        self.trim();
        let speech = self.speech();
        let mut runs = Vec::with_capacity(self.pieces.len() + 2 * speech.len());
        for Piece { run, kind } in self.pieces {
            if kind == Kind::Text { cut(run, &speech, &mut runs) } else { runs.push(run) }
        }
        runs.retain(|run| run.look != Look::default());
        Words { text: self.text, runs, speech, links: self.links }
    }

    /// Where somebody speaks. A tag can stand in the middle of it, but the quotes inside one are
    /// nobody's words.
    fn speech(&self) -> Vec<Range<usize>> {
        let said = |piece: &&Piece| piece.kind != Kind::Tag;
        let mut words = String::with_capacity(self.text.len());
        let (mut starts, mut code) = (Vec::new(), Vec::new());
        for piece in self.pieces.iter().filter(said) {
            let start = words.len();
            starts.push((start, piece.run.range.start));
            words.push_str(&self.text[piece.run.range.clone()]);
            if piece.kind == Kind::Code {
                code.push(start..words.len());
            }
        }
        let place = |at: usize| {
            let (start, in_text) = starts[starts.partition_point(|(start, _)| *start <= at) - 1];
            in_text + at - start
        };
        let found = dialogue::speech(&words, &code).into_iter();
        found.map(|quote| place(quote.start)..place(quote.end - 1) + 1).collect()
    }
}

/// Cuts a run where speech starts and ends, and colours what is spoken.
fn cut(run: Run, speech: &[Range<usize>], runs: &mut Vec<Run>) {
    let mut at = run.range.start;
    let from = speech.partition_point(|quote| quote.end <= at);
    for quote in speech[from..].iter().take_while(|quote| quote.start < run.range.end) {
        if at < quote.start {
            runs.push(Run { range: at..quote.start, look: run.look });
            at = quote.start;
        }
        let end = quote.end.min(run.range.end);
        runs.push(Run { range: at..end, look: Look { ink: Ink::Speech, ..run.look } });
        at = end;
    }
    if at < run.range.end {
        runs.push(Run { range: at..run.range.end, look: run.look });
    }
}

/// Where a link leads, written as an address has to be. Nowhere, unless it is somewhere a link in a
/// message may lead: anything else is somebody trying something.
fn address(url: &str) -> String {
    let scheme = url.split_once(':').map(|(scheme, _)| scheme.to_ascii_lowercase());
    if !matches!(scheme.as_deref(), Some("http" | "https" | "mailto")) {
        return String::new();
    }
    let mut address = String::with_capacity(url.len());
    for (at, byte) in url.bytes().enumerate() {
        let escape = |rest: &[u8]| matches!(rest, [a, b, ..] if a.is_ascii_hexdigit() && b.is_ascii_hexdigit());
        match byte {
            b'!' | b'#' | b'$' | b'&'..=b';' | b'=' | b'?'..=b'Z' | b'_' | b'a'..=b'z' | b'~' => {
                address.push(byte.into())
            }
            b'%' if escape(&url.as_bytes()[at + 1..]) => address.push('%'),
            _ => _ = write!(address, "%{byte:02X}"),
        }
    }
    address
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words of the only paragraph.
    fn words(text: &str) -> Words {
        match read(text).as_slice() {
            [Block::Paragraph(words)] => words.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn looks(text: &str) -> Vec<(String, Look)> {
        let words = words(text);
        words.runs.iter().map(|run| (words.text[run.range.clone()].to_owned(), run.look)).collect()
    }

    fn ink(ink: Ink) -> Look {
        Look { ink, ..Look::default() }
    }

    #[test]
    fn a_line_break_counts_and_spaces_in_a_row_do_not() {
        assert_eq!(words("One  two\nthree   \n   four\tfive").text, "One two\nthree\nfour five");
        assert_eq!(words("a `b  c`  d").text, "a b  c d");
        // The space that ends the code is the code's own.
        assert_eq!(words("`` b ` ``  c").text, "b ` c");
    }

    #[test]
    fn html_is_text() {
        assert_eq!(words("a <b>bold</b> move").text, "a <b>bold</b> move");
        let blocks = read("<div>\n  \"Hello\"\n</div>\n\nafter");
        let [Block::Line(html), Block::Paragraph(_)] = blocks.as_slice() else { panic!("{blocks:?}") };
        assert_eq!((html.text.as_str(), html.speech.len()), ("<div> \"Hello\" </div>", 0));
    }

    #[test]
    fn the_innermost_colour_wins() {
        let strong = Look { strong: true, slanted: true, ink: Ink::Strong, ..Look::default() };
        let slanted = Look { ink: Ink::Emphasis, ..strong };
        assert_eq!(looks("***both***"), [("both".into(), strong)]);
        assert_eq!(
            looks("**a *b* c**"),
            [
                ("a ".into(), Look { slanted: false, ..strong }),
                ("b".into(), slanted),
                (" c".into(), Look { slanted: false, ..strong }),
            ]
        );
    }

    #[test]
    fn speech_is_coloured_through_emphasis_but_not_through_code() {
        let quote = words("\"No, *never*,\" she said");
        assert_eq!(quote.speech.first(), Some(&(0..12)));
        assert_eq!(
            looks("\"No, *never*,\" she said"),
            [
                ("\"No, ".into(), ink(Ink::Speech)),
                ("never".into(), Look { slanted: true, ..ink(Ink::Speech) }),
                (",\"".into(), ink(Ink::Speech)),
            ]
        );
        assert!(words("\"press `x` now\"").speech.is_empty());
    }

    #[test]
    fn nobody_says_a_tag() {
        let said = words("<i class=\"x\">\"I <b>won't</b>,\"</i> he said");
        assert_eq!(&said.text[said.speech[0].clone()], "\"I <b>won't</b>,\"");
        let spoken: Vec<_> = said.runs.iter().map(|run| &said.text[run.range.clone()]).collect();
        assert_eq!(spoken, ["\"I ", "won't", ",\""]);
    }

    #[test]
    fn a_list_is_close_or_roomy_all_through() {
        let items = |text: &str| match read(text).as_slice() {
            [Block::List(list)] => list.clone(),
            other => panic!("{other:?}"),
        };
        let close = items("- a\n- b");
        assert!(close.items.iter().all(|item| matches!(item.blocks[..], [Block::Line(_)])));
        assert_eq!(close.from, None);
        let roomy = items("3. a\n\n4. b\n5. c");
        assert!(roomy.items.iter().all(|item| matches!(item.blocks[..], [Block::Paragraph(_)])));
        assert_eq!(roomy.from, Some(3));
        assert_eq!(
            items("- [x] a\n- [ ] b\n- c").items.iter().map(|item| item.ticked).collect::<Vec<_>>(),
            [Some(true), Some(false), None]
        );
    }

    #[test]
    fn a_link_leads_somewhere_a_browser_can_open() {
        let url = |text: &str| words(text).links.into_iter().map(|link| link.url).collect::<Vec<_>>();
        assert_eq!(url("[a](https://a.b/c) and https://d.e."), ["https://a.b/c", "https://d.e"]);
        assert_eq!(url("[a](javascript:alert(1)) [b](file:///etc/passwd)"), ["", ""]);
        assert_eq!(url("[a][b]\n\n[b]: https://c.d"), ["https://c.d"]);
        assert_eq!(url("![A map](https://e.f/g.png)"), ["https://e.f/g.png"]);
        assert_eq!(url("[a](https://b.c/灯%20[x%zz)"), ["https://b.c/%E7%81%AF%20%5Bx%25zz"]);
    }

    #[test]
    fn nothing_brings_it_down() {
        for part in ["> ", "- ", "1. ", "*", "**a ", "_*", "[", "![", "`", "~~a", "| a ", "\"", "<b>", "&", "\\"] {
            read(&part.repeat(20_000));
            read(&format!("{part}\n").repeat(5_000));
        }
        let bits = [
            "*", "_", "~~", "`", "```\n", "\n", "\n\n", "  ", "\t", "> ", "- ", "1. ", "# ", "|", "|-|\n", "[a]",
            "(b)", "<!--", "é",
        ];
        let mut random = crate::random::Random::seeded(4);
        for _ in 0..3_000 {
            let text: String = (0..40).filter_map(|_| random.index(bits.len()).map(|at| bits[at])).collect();
            read(&text);
        }
    }

    #[test]
    fn every_row_of_a_table_is_as_long() {
        let blocks = read("| a | b |\n| - | - |\n| 1 |\n| 1 | 2 | 3 |");
        let [Block::Table(rows)] = blocks.as_slice() else { panic!("{blocks:?}") };
        assert_eq!(rows.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2, 2]);
    }
}
