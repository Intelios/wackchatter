//! Where somebody writes on a card: texts whose macros stand out, short lines, and words in a row.

use std::ops::Range;

use rune::{Cursor, El, Key, KeyEvent, Span, TextDecoration, TextEdit, TextStyle, Tx, col, el, row, text, text_input};
use wackchatter_story::card::talk::Line;
use wackchatter_story::card::work::{Edit, LINES, TEXTS, Update, Work, macros, own_macros};

use super::{adds, find};
use crate::app::App;
use crate::controls::refill;
use crate::icons::{self, icon};
use crate::inspect::grouped;
use crate::spelling::spelled;
use crate::theme::{Theme, body, display};

/// Long texts, and those for a model or for people who read a card.
const PROSE: TextStyle = TextStyle { line_height: 27.52, ..body(16.0, 400.0) };
const NOTES: TextStyle = TextStyle { line_height: 24.75, ..body(15.0, 400.0) };

/// A place on the card that somebody writes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Spot {
    Name,
    /// One of its texts, long or short, by its key.
    Text(&'static str),
    /// Another greeting than the first message, by its number.
    Greeting(u32),
    Update(u32),
    /// What an update is called.
    Label(u32),
    /// A line of an example: which example, and which line in it.
    Said(usize, usize),
    /// Another word for a list, which isn't in it yet.
    Adding(&'static str),
}

impl Spot {
    /// What its field is called.
    pub fn key(self) -> String {
        format!("studio {self:?}")
    }

    /// All that a card has.
    pub fn all(work: &Work, talks: &[Vec<Line>]) -> Vec<Self> {
        let texts = TEXTS.iter().map(|(key, ..)| Self::Text(key)).chain(LINES.iter().map(|(key, _)| Self::Text(key)));
        let greetings = work.greetings().iter().map(|(id, _)| Self::Greeting(*id));
        let updates = work.updates().iter().flat_map(|(id, _)| [Self::Update(*id), Self::Label(*id)]);
        let said = talks.iter().enumerate().flat_map(|(n, talk)| (0..talk.len()).map(move |line| Self::Said(n, line)));
        let first = [Self::Name, Self::Text("first_mes"), Self::Text("mes_example")].into_iter();
        let mut all: Vec<Self> = Vec::new();
        for spot in first.chain(texts).chain(greetings).chain(updates).chain(said) {
            if !all.contains(&spot) {
                all.push(spot);
            }
        }
        all
    }

    /// What the card says there.
    pub fn says<'w>(self, work: &'w Work, talks: &'w [Vec<Line>]) -> Option<&'w str> {
        Some(match self {
            Self::Name => work.name(),
            Self::Text(key) => work.text(key),
            Self::Greeting(id) => &work.greetings().iter().find(|(own, _)| *own == id)?.1,
            Self::Update(id) => &work.updates().iter().find(|(own, _)| *own == id)?.1.text,
            Self::Label(id) => &work.updates().iter().find(|(own, _)| *own == id)?.1.label,
            Self::Said(talk, line) => &talks.get(talk)?.get(line)?.text,
            Self::Adding(_) => return None,
        })
    }
}

impl App {
    fn craft_field(&mut self, spot: Spot) -> Option<&mut TextEdit> {
        match spot {
            Spot::Adding(_) => Some(self.studio.fields.entry(spot).or_default()),
            _ => self.studio.fields.get_mut(&spot),
        }
    }

    /// Somebody typed there.
    pub fn typed_on_card(&mut self, spot: Spot) {
        let Some(typed) = self.studio.fields.get(&spot).map(|edit| edit.text.clone()) else { return };
        let label = |app: &Self, id: u32| {
            let work = app.studio.work.as_ref()?;
            work.updates().iter().find(|(own, _)| *own == id).map(|(_, update)| update.clone())
        };
        match spot {
            Spot::Name => self.name_card(&typed),
            Spot::Adding(_) => {}
            Spot::Text(key) => {
                // Somebody who takes all of it out is about to write something else.
                self.studio.opened.insert(key);
                self.recraft(Edit::Text(key, typed));
            }
            Spot::Greeting(id) => self.recraft(Edit::Greet(id, typed)),
            Spot::Update(id) => {
                if let Some(before) = label(self, id) {
                    self.recraft(Edit::Update(id, Update { text: typed, ..before }));
                }
            }
            Spot::Label(id) => {
                if let Some(before) = label(self, id) {
                    self.recraft(Edit::Update(id, Update { label: typed, ..before }));
                }
            }
            Spot::Said(talk, line) => self.say_in_example(talk, line, typed),
        }
    }

    /// Somebody is done with its name. A card without one keeps the last it had.
    pub fn finish_name(&mut self) {
        if self.studio.names.take().is_none() {
            return;
        }
        let Some(name) = self.studio.work.as_ref().map(|work| work.name().to_owned()) else { return };
        if let Some(edit) = self.studio.fields.get_mut(&Spot::Name) {
            refill(edit, name);
        }
    }

    fn name_card(&mut self, typed: &str) {
        let name = typed.trim();
        if name.is_empty() {
            return;
        }
        if let Some(work) = &mut self.studio.work {
            std::sync::Arc::make_mut(work).rename(name);
        }
        self.craft(wackchatter_engine::Craft::Rename(name.to_owned()));
    }

    /// Has a text that says nothing be there, for somebody who means to write it.
    fn unfold_text(&mut self, key: &'static str, tx: &mut Tx) {
        self.studio.opened.insert(key);
        tx.focus_when_shown(Spot::Text(key).key(), false);
    }

    fn change_words(&mut self, list: &'static str, change: impl FnOnce(&mut Vec<String>)) {
        let Some(work) = &self.studio.work else { return };
        let mut words: Vec<String> = work.list(list).into_iter().map(str::to_owned).collect();
        let before = words.clone();
        change(&mut words);
        if words != before {
            self.recraft(Edit::List(list, words));
        }
    }

    /// Takes in the word that was typed at the end of a list.
    pub(super) fn add_word(&mut self, list: &'static str) {
        let Some(edit) = self.studio.fields.get_mut(&Spot::Adding(list)) else { return };
        let word = edit.text.trim().to_owned();
        refill(edit, "");
        self.change_words(list, |words| {
            if !word.is_empty() && !words.contains(&word) {
                words.push(word);
            }
        });
    }
}

/// What a text is called, with how many tokens it takes.
pub fn head(label: &str, tokens: Option<usize>, theme: &Theme) -> El {
    let font = TextStyle { tracking: 0.92, line_height: 17.25, ..body(11.5, 400.0) };
    let label = text(label.to_uppercase()).font(font).color(theme.muted).nowrap();
    row()
        .w_full()
        .items_baseline()
        .gap(10.0)
        .child(label)
        .child(el().grow(1.0))
        .children(tokens.map(|n| counted(n, theme)))
}

/// So many tokens, in words.
pub fn counted(tokens: usize, theme: &Theme) -> El {
    let font = TextStyle { line_height: 18.0, ..body(12.0, 400.0) };
    let number = text(grouped(tokens as u64)).font(TextStyle { weight: 500.0, ..font }).font_features([(*b"tnum", 1)]);
    let words = text(if tokens == 1 { "token" } else { "tokens" }).font(font).color(theme.faint).nowrap();
    row().items_baseline().gap(4.0).child(number.color(theme.soft).nowrap()).child(words)
}

/// Puts a name over a field.
pub fn labelled(label: &str, tokens: Option<usize>, field: El, theme: &Theme) -> El {
    col().w_full().min_w(0.0).gap(8.0).child(head(label, tokens, theme)).child(field)
}

/// The macros of a text, and those among them that nothing knows.
fn inked(says: &str, own: &[&str], theme: &Theme) -> (Vec<Span>, Vec<Range<usize>>) {
    let mut unknown = Vec::new();
    let spans = macros(says, own).into_iter().map(|(at, _, known)| {
        let (ink, behind) = if known { (theme.accent, theme.accent_soft) } else { (theme.danger, theme.danger_soft) };
        let span = Span::new(at.start, at.end).color(ink).bg(behind, 1.5);
        if !known {
            unknown.push(at);
        }
        span
    });
    (spans.collect(), unknown)
}

/// How a text is written: at length as in a chat, or as a note.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Prose,
    Notes,
}

/// A text of the card. It grows with what is in it and never scrolls by itself.
pub fn writes(app: &App, spot: Spot, label: impl Into<String>, way: Way, hint: &'static str) -> El {
    let theme = &app.look.theme;
    let nothing = TextEdit::default();
    let edit = app.studio.fields.get(&spot).unwrap_or(&nothing);
    let own = if let Spot::Text(key) = spot { own_macros(key) } else { &[] };
    let (spans, unknown) = inked(&edit.text, own, theme);
    let wavy = unknown.into_iter().map(|at| TextDecoration::underline(at).wavy().color(theme.danger).offset(4.0));
    let (font, pad) = if way == Way::Prose { (PROSE, [20.0, 16.0]) } else { (NOTES, [16.0, 13.0]) };
    let field = text_input(edit, font)
        .key(spot.key())
        .w_full()
        .min_w(0.0)
        .px(pad[0])
        .py(pad[1])
        .radius(14.0)
        .fill(theme.raised)
        .wrap_anywhere()
        .color(theme.text)
        .placeholder(hint, theme.faint)
        .caret(theme.accent, theme.selection)
        .spans(spans)
        .span_radius(5.0)
        .text_decorations(wavy)
        .return_inserts_newline(true)
        .focus_ring(1.0, -1.0, theme.accent_line)
        .focus_ring_always()
        .label(label.into());
    let typed = move |app: &mut App, _: &mut Tx| app.typed_on_card(spot);
    spelled(field, app, spot.key(), edit, move |app| app.craft_field(spot), typed)
}

/// Something short, on one line.
pub fn line(app: &App, spot: Spot, label: impl Into<String>, hint: &'static str) -> El {
    let font = TextStyle { line_height: 22.5, ..body(15.0, 400.0) };
    let theme = &app.look.theme;
    let nothing = TextEdit::default();
    short(app.studio.fields.get(&spot).unwrap_or(&nothing), spot, font, [44.0, 14.0, 12.0], hint, theme)
        .label(label.into())
        .on_input_change(move |app: &mut App, _: &mut Tx| app.typed_on_card(spot))
        .on_submit(|_: &mut App, tx: &mut Tx| tx.blur())
}

/// The same, this tall, with this much beside it and corners this round.
pub fn short(
    edit: &TextEdit,
    spot: Spot,
    font: TextStyle,
    [tall, beside, round]: [f32; 3],
    hint: &'static str,
    theme: &Theme,
) -> El {
    text_input(edit, font)
        .key(spot.key())
        .single_line()
        .w_full()
        .min_w(0.0)
        .h(tall)
        .px(beside)
        .py((tall - font.line_height) / 2.0)
        .radius(round)
        .fill(theme.raised)
        .color(theme.text)
        .placeholder(hint, theme.faint)
        .caret(theme.accent, theme.selection)
        .focus_ring(1.0, -1.0, theme.accent_line)
        .focus_ring_always()
        .on_edit_opt(move |app: &mut App| app.craft_field(spot))
}

/// What the card is called. While somebody is in it, it says what they typed, and not what is left of
/// that in a name.
pub fn name(app: &App) -> El {
    let theme = &app.look.theme;
    let nothing = TextEdit::default();
    let edit = app.studio.fields.get(&Spot::Name).unwrap_or(&nothing);
    let font = TextStyle { tracking: -0.6, line_height: 36.0, ..display(30.0, 750.0) };
    short(edit, Spot::Name, font, [58.0, 14.0, 12.0], "Name", theme)
        .label_static("Name")
        .on_focus_change(|app: &mut App, here: bool, _: &mut Tx| {
            if here {
                app.studio.names = app.studio.work.as_ref().map(|work| work.name().to_owned());
            } else {
                app.finish_name();
            }
        })
        .on_input_change(|app: &mut App, _: &mut Tx| app.typed_on_card(Spot::Name))
        .on_submit(|_: &mut App, tx: &mut Tx| tx.blur())
        .on_input_key(|app: &mut App, event: &KeyEvent, _: &mut Tx| {
            let Some(before) = app.studio.names.clone().filter(|_| event.key == Key::Escape) else { return false };
            let Some(edit) = app.studio.fields.get_mut(&Spot::Name).filter(|edit| edit.text != before) else {
                return false;
            };
            refill(edit, &*before);
            app.name_card(&before);
            true
        })
}

/// Texts that are only there once they say something, or somebody means to write them. The others are
/// a button each.
pub fn folding(
    app: &App,
    fields: &[(&'static str, &'static str)],
    draw: impl Fn(&'static str, &'static str) -> El,
) -> Vec<El> {
    let theme = &app.look.theme;
    let says = |key: &str| {
        let work = app.studio.work.as_ref();
        work.is_some_and(|work| !work.text(key).trim().is_empty() || !work.list(key).is_empty())
    };
    let (shown, folded): (Vec<_>, Vec<_>) =
        fields.iter().partition(|(key, _)| says(key) || app.studio.opened.contains(key));
    let shown = shown.into_iter().map(|&(key, label)| draw(key, label).key(format!("text {key}")));
    let buttons = folded.into_iter().map(|&(key, label)| {
        adds(label, 13.5, 40.0, theme)
            .key(format!("write {key}"))
            .on_press(move |app: &mut App, tx: &mut Tx| app.unfold_text(key, tx))
    });
    let buttons: Vec<El> = buttons.collect();
    let buttons = (!buttons.is_empty()).then(|| row().key("folded").w_full().flex_wrap().gap(8.0).children(buttons));
    shown.chain(buttons).collect()
}

/// Words in a row, such as tags. Return or a comma adds one, and Backspace takes the last one away.
pub fn words(app: &App, list: &'static str, label: &'static str, hint: &'static str) -> El {
    let theme = &app.look.theme;
    let font = TextStyle { line_height: 19.5, ..body(13.0, 400.0) };
    let all = app.studio.work.as_ref().map(|work| work.list(list)).unwrap_or_default();
    let chips = all.iter().enumerate().map(|(at, word)| {
        let remove = el()
            .size(20.0, 20.0)
            .center()
            .radius(10.0)
            .hover_group()
            .hover_fill(theme.hover)
            .cursor(Cursor::Pointer)
            .label(format!("Remove {word}"))
            .on_press(move |app: &mut App, _: &mut Tx| {
                app.change_words(list, |words| {
                    if at < words.len() {
                        words.remove(at);
                    }
                });
            })
            .child(icon(&icons::CLOSE, 10.0, theme.faint).group_color(theme.text));
        row()
            .key(find::word(list, at, word))
            .h(30.0)
            .max_w_frac(1.0)
            .items_center()
            .gap(4.0)
            .pl(12.0)
            .pr(6.0)
            .radius(15.0)
            .fill(theme.raised)
            .child(text((*word).to_owned()).font(font).color(theme.soft).truncate().shrink().min_w(0.0))
            .child(remove)
    });
    let spot = Spot::Adding(list);
    let nothing = TextEdit::default();
    let add = text_input(app.studio.fields.get(&spot).unwrap_or(&nothing), font)
        .key(spot.key())
        .single_line()
        .w(if hint.len() > 12 { 230.0 } else { 150.0 })
        .h(30.0)
        .px(12.0)
        .py(5.25)
        .radius(15.0)
        .border(1.0, theme.line_strong)
        .border_dash(3.0, 3.0)
        .color(theme.text)
        .placeholder(hint, theme.faint)
        .caret(theme.accent, theme.selection)
        .focus_ring(1.0, -1.0, theme.accent_line)
        .focus_ring_always()
        .label_static(label)
        .on_edit_opt(move |app: &mut App| app.craft_field(spot))
        .on_submit(move |app: &mut App, _: &mut Tx| app.add_word(list))
        .on_input_key(move |app: &mut App, event: &KeyEvent, _: &mut Tx| {
            let is_empty = app.studio.fields.get(&spot).is_none_or(|edit| edit.text.is_empty());
            match &event.key {
                // A link has commas in it now and then, and a tag never does.
                Key::Text(typed) if typed == "," && list == "tags" => app.add_word(list),
                Key::Backspace if is_empty => app.change_words(list, |words| _ = words.pop()),
                _ => return false,
            }
            true
        })
        .on_focus_change(move |app: &mut App, here: bool, _: &mut Tx| {
            if !here {
                app.add_word(list);
            }
        });
    row().w_full().flex_wrap().items_center().gap(6.0).children(chips).child(add)
}
