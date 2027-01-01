//! A text of the draft where it stands on the card: somebody can write in it, and what the last reply
//! did to it is lit word by word.

use std::borrow::Cow;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use rune::text::{InlineAlign, InlineBox};
use rune::{
    Beat, Color, Cursor, El, LoopSpec, Sequence, Span, TextEdit, TextHighlight, TextStyle, Tx, col, el, memo, rich,
    row, text, text_input,
};
use serde_json::Value;
use wackchatter_engine::Work;
use wackchatter_engine::cocreator::Kind;
use wackchatter_engine::session::{DETAILS, Lit, Session, Writing};
use wackchatter_story::ink::{Ink, Shade, ink, shades};
use wackchatter_story::lore;
use wackchatter_story::marks::Bit;

use super::{Armed, Cocreator};
use crate::app::App;
use crate::chat::{Voice, along_letters, selectable};
use crate::controls::{QUICK, disarms, refill};
use crate::icons::{self, icon};
use crate::spelling::spelled;
use crate::theme::{Theme, Tint, body, display, tint};

/// What a card's texts are written in.
pub const PROSE: TextStyle = TextStyle { line_height: 24.8, ..TextStyle::new(15.5, 400.0) };
/// Around a part of the card: at its sides, and over and under it.
pub const PAD: [f32; 2] = [26.0, 22.0];
/// The margin that the names of the parts stand in, and what is between it and the texts.
const NAMES: f32 = 136.0;
const BESIDE: f32 = 24.0;
/// With less room than this for a text beside it, there is no margin, and the names stand over the texts.
const LEAST: f32 = 340.0;
/// With less room than this over a text, what can be done about a change in it has no words.
const ROOMY: f32 = 520.0;
/// A text longer than this is folded until somebody reads it, to this many lines.
const LONG: usize = 1_400;
const LINES: f32 = 9.0;

/// What the field of a place is called.
pub fn key(place: &str) -> String {
    format!("field {place}")
}

/// Whether a place holds words with commas between them.
fn is_list(place: &str) -> bool {
    place.ends_with("/keys") || place == "source"
}

/// What stands at a place, as a field says it.
fn written(value: &Value, place: &str) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(items) if is_list(place) => {
            let keys: Vec<&str> = items.iter().filter_map(Value::as_str).collect();
            lore::join(&keys)
        }
        _ => String::new(),
    }
}

/// What somebody typed there, as the draft has it. A place that says nothing isn't there.
fn read(typed: &str, place: &str) -> Value {
    if is_list(place) {
        let keys = lore::split(typed);
        return if keys.is_empty() { Value::Null } else { keys.into() };
    }
    if typed.is_empty() { Value::Null } else { typed.into() }
}

/// The places of a draft that somebody writes in.
fn places(session: &Session) -> Vec<String> {
    let draft = &session.draft;
    if session.kind == Kind::Preset {
        let blocks = draft.list("prompts").into_iter();
        return blocks.flat_map(|id| ["name", "content"].map(|part| format!("prompt/{id}/{part}"))).collect();
    }
    let fields = [
        "name",
        "description",
        "personality",
        "scenario",
        "first_mes",
        "mes_example",
        "creator_notes",
        "system_prompt",
        "post_history_instructions",
        "creator",
        "character_version",
        "nickname",
        "source",
    ];
    let greetings = draft.list("greetings").into_iter().map(|id| format!("greeting/{id}"));
    let entries = draft.list("entries").into_iter();
    let entries = entries.flat_map(|id| ["name", "keys", "text"].map(|part| format!("entry/{id}/{part}")));
    let updates = draft.list("updates").into_iter();
    let updates = updates.flat_map(|id| ["label", "text"].map(|part| format!("update/{id}/{part}")));
    fields.into_iter().map(str::to_owned).chain(greetings).chain(entries).chain(updates).collect()
}

impl App {
    /// Has the fields say what the draft does, once that has all of what was typed in them (`all`). A place that
    /// is new has a field at once: it is drawn already, and somebody is about to write in it.
    pub(super) fn follow_draft(&mut self, session: &Session, all: bool) {
        let places = places(session);
        let fields = &mut self.cocreator.fields;
        if !all {
            for place in places.into_iter() {
                let says = written(session.draft.get(&place), &place);
                fields.entry(place.into()).or_insert_with(|| TextEdit::new(says));
            }
            return;
        }
        fields.retain(|place, _| places.iter().any(|there| **there == **place));
        for place in places {
            let says = written(session.draft.get(&place), &place);
            match fields.get_mut(&*place) {
                Some(edit) if is_list(&place) => {
                    // A comma that was only just typed has nothing behind it yet.
                    if read(&edit.text, &place) != read(&says, &place) {
                        refill(edit, says);
                    }
                }
                Some(edit) if *edit.text != *says => refill(edit, says),
                Some(_) => {}
                None => _ = fields.insert(place.into(), TextEdit::new(says)),
            }
        }
        let empty = |place: &str| session.draft.get(place).is_null();
        self.cocreator.opened.retain(|place| empty(place));
    }

    /// Somebody typed in the field of this place.
    fn typed_in(&mut self, place: &str) {
        let Some(edit) = self.cocreator.fields.get(place) else { return };
        let value = read(&edit.text, place);
        self.type_into(place, value);
    }

    /// Has an empty place be there, for somebody who means to write in it.
    pub(super) fn open_place(&mut self, place: &str, tx: &mut Tx) {
        self.cocreator.opened.insert(place.into());
        tx.focus_when_shown(key(place), false);
    }
}

/// Whether nothing of what stood there before is gone.
fn nothing_gone(lit: Option<&Lit>) -> bool {
    lit.is_none_or(|lit| lit.is_new() || !lit.bits.iter().any(|(bit, _)| *bit == Bit::Gone))
}

impl Cocreator {
    /// Whether a changed text shows what stood there before as well. A block of a preset does until
    /// somebody hides it: how it was put is what a change to it is about.
    fn shows_before(&self, kind: Kind, place: &str) -> bool {
        self.before.contains(place) != (kind == Kind::Preset)
    }

    /// As if somebody had asked for what stood there before.
    #[cfg(any(debug_assertions, test))]
    pub fn show_before(&mut self, place: &str) {
        self.before.insert(place.into());
    }
}

/// What a reply did to something that is more than one place: an entry has a name, its keys and a text.
#[derive(Default)]
pub struct Touched {
    /// The edits that still stand, and those that were undone.
    pub edits: Vec<u32>,
    pub undone: Vec<u32>,
    /// Nothing was there before.
    pub new: bool,
}

impl Touched {
    /// Everything the last reply did to the places whose names begin like this.
    pub fn of(session: &Session, begins: &str) -> Self {
        let exact = session.marks.iter().any(|lit| *lit.place == *begins);
        let mine = |lit: &&Lit| if exact { *lit.place == *begins } else { lit.place.starts_with(begins) };
        let mut touched = Self::default();
        let mut all_new = true;
        for lit in session.marks.iter().filter(mine) {
            let more = |to: &mut Vec<u32>, from: &[u32]| {
                let new: Vec<u32> = from.iter().filter(|edit| !to.contains(edit)).copied().collect();
                to.extend(new);
            };
            more(&mut touched.edits, &lit.edits);
            more(&mut touched.undone, &lit.undone);
            all_new &= lit.is_new();
        }
        touched.new = all_new && !touched.edits.is_empty();
        touched
    }

    /// Whether there is anything to say about it.
    pub fn is_any(&self) -> bool {
        !self.edits.is_empty() || !self.undone.is_empty()
    }
}

/// Written on what is new, and behind it.
pub fn new_ink(theme: &Theme) -> [Color; 2] {
    [theme.character.at(0.93, 0.08, 1.0), theme.character.at(0.8, 0.14, 0.17)]
}

/// Says that nothing was there before.
pub fn new_tag(theme: &Theme) -> El {
    row()
        .key("new")
        .h(20.0)
        .items_center()
        .px(9.0)
        .radius(10.0)
        .fill(theme.accent)
        .child(text("New").font(body(11.5, 650.0)).color(theme.accent_ink).nowrap())
}

fn lit(range: Range<usize>, theme: &Theme) -> Span {
    let [ink, behind] = new_ink(theme);
    Span::new(range.start, range.end).color(ink).bg(behind, 2.0)
}

/// What the parts of a text look like, as a chat would show them.
pub type Shades = Rc<[(Range<usize>, Shade)]>;

impl Cocreator {
    /// How a text looks where it is written. Reading one takes longer than drawing it, and most frames have the
    /// same ones as the last.
    fn shaded(&self, name: &str, says: &str) -> Shades {
        let mut hasher = DefaultHasher::new();
        says.hash(&mut hasher);
        let print = hasher.finish();
        let mut known = self.shades.borrow_mut();
        if let Some((_, shades)) = known.get(name).filter(|(of, _)| *of == print) {
            return Rc::clone(shades);
        }
        let shades: Shades = shades(says).into();
        known.insert(name.into(), (print, Rc::clone(&shades)));
        shades
    }
}

/// How a text is coloured, by where it is.
enum Look {
    /// What somebody says and does looks as it does in a chat.
    Prose(Shades, Voice),
    /// Only the macros in it are special.
    Plain,
}

impl Look {
    /// `name` is what the text is known by. A text that is shown in two ways has two.
    fn of(app: &App, session: &Session, place: &str, name: &str, says: &str) -> Self {
        let short = DETAILS.contains(&place)
            || ["name", "keys", "label"].iter().any(|part| place.rsplit('/').next() == Some(part));
        if session.kind == Kind::Preset || short {
            return Self::Plain;
        }
        let voice = Voice::new(&session.who.colors.speech, false, &app.look.theme);
        Self::Prose(app.cocreator.shaded(name, says), voice)
    }

    /// The colours of `says`, which begins at `from` in the text this is about. The words that are new have
    /// their ground, and keep whatever else they are.
    fn spans(&self, says: &str, from: usize, new: impl Iterator<Item = Range<usize>>, theme: &Theme) -> Vec<Span> {
        let mut spans: Vec<Span> = new.map(|at| lit(at, theme)).collect();
        let (shades, voice) = match self {
            Self::Prose(shades, voice) => (shades, voice),
            Self::Plain => {
                let macros = ink(says).into_iter().filter(|(_, ink)| *ink == Ink::Macro);
                spans.extend(macros.map(|(at, _)| Span::new(at.start, at.end).color(theme.accent)));
                return spans;
            }
        };
        for (range, shade) in shades.iter() {
            let (start, end) = (range.start.max(from), range.end.min(from + says.len()));
            if start >= end {
                continue;
            }
            let at = start - from..end - from;
            let whole = || Span::new(at.start, at.end);
            if shade.strong || shade.slanted {
                let set = if shade.strong { whole().weight(650.0) } else { whole() };
                spans.push(if shade.slanted { set.italic() } else { set });
            }
            let color = match shade.ink {
                Some(Ink::Act) => theme.muted,
                Some(Ink::Code) => theme.code,
                Some(Ink::Macro) => theme.accent,
                Some(Ink::Say) => match voice {
                    Voice::Plain => continue,
                    Voice::One(color) => *color,
                    Voice::Many(colors) => {
                        let Some(words) = says.get(at.clone()) else { continue };
                        along_letters(words, colors, |letter, color| {
                            spans.push(Span::new(at.start + letter.start, at.start + letter.end).color(color));
                        });
                        continue;
                    }
                },
                Some(Ink::Command) | None => continue,
            };
            spans.push(whole().color(color));
        }
        spans
    }
}

/// The words of a text that are new. Something new as a whole says so in another way.
fn news<'a>(lit: Option<&'a Lit>, says: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
    let lit = lit.filter(|lit| !lit.is_new() && !lit.edits.is_empty());
    let bits = lit.into_iter().flat_map(|lit| lit.bits.iter());
    bits.filter(|(bit, at)| *bit == Bit::New && says.get(at.clone()).is_some()).map(|(_, at)| at.clone())
}

/// Where something is in a text.
type Places = Vec<Range<usize>>;

/// A text with what stood there before in front of what came in its place, and where the two are.
fn both(lit: &Lit, now: &str) -> (String, Places, Places) {
    let before = lit.before.as_str().unwrap_or_default();
    let (mut all, mut gone, mut new) = (String::new(), Vec::new(), Vec::new());
    for (bit, at) in lit.bits.iter() {
        let from = if *bit == Bit::Gone { before } else { now };
        let Some(words) = from.get(at.clone()) else { continue };
        let start = all.len();
        all.push_str(words);
        match bit {
            Bit::Same => continue,
            Bit::New => new.push(start..all.len()),
            Bit::Gone => {
                gone.push(start..all.len());
                // The space around a change is in neither of its two halves.
                if !all.ends_with(char::is_whitespace) {
                    all.push(' ');
                }
            }
        }
    }
    (all, gone, new)
}

/// What was done to a text that shows what stood there before, too.
fn with_before<'a>(app: &App, session: &'a Session, place: &str) -> Option<&'a Lit> {
    let lit = session.marks.iter().find(|lit| *lit.place == *place);
    let state = &app.cocreator;
    let shows = state.shows_before(session.kind, place) && !(session.kind == Kind::Preset && nothing_gone(lit));
    // Whoever writes in it has only what is there.
    let shows = shows && state.writing.as_deref() != Some(place);
    lit.filter(|lit| shows && !lit.edits.is_empty())
}

/// What a text with what stood there before is called.
fn both_key(place: &str) -> String {
    format!("both of {place}")
}

/// What a place says on the page, and what the element it is in is called. One that a model writes in right now
/// is in many.
pub fn reads<'a>(app: &'a App, session: &'a Session, place: &str) -> (Option<String>, Cow<'a, str>) {
    let says = session.draft.text(place);
    if session.live.as_ref().is_some_and(|live| live.at(place).is_some()) {
        return (None, says.into());
    }
    if let Some(lit) = with_before(app, session, place) {
        return (Some(both_key(place)), both(lit, says).0.into());
    }
    let typed = app.cocreator.fields.get(place).map(|edit| &*edit.text);
    (Some(key(place)), typed.unwrap_or(says).into())
}

/// The text itself: a field, or what it is while something is written there, or with what was there
/// before.
pub fn words(app: &App, session: &Session, place: &str, label: &str, font: TextStyle, hint: &'static str) -> El {
    let theme = &app.look.theme;
    if let Some(writing) = session.live.as_ref().and_then(|live| live.at(place)) {
        let says = session.draft.text(place);
        let draw = || arriving(app, says, writing, font, &Look::of(app, session, place, place, says));
        if !writing.is_whole {
            return draw();
        }
        // A long one costs more than the one that is written, and nothing about it changes any more.
        let bits: Vec<_> = writing.bits.iter().map(|(bit, at)| (*bit == Bit::New, at.start, at.end)).collect();
        let same = (says, &writing.instead_of, bits, app.look.revision, font.size.to_bits());
        return memo(format!("all of {place}"), same, draw);
    }
    let lit = session.marks.iter().find(|lit| *lit.place == *place);
    let state = &app.cocreator;
    if let Some(lit) = with_before(app, session, place) {
        let (all, gone, new) = both(lit, session.draft.text(place));
        let first = gone.iter().chain(&new).min_by_key(|at| at.start).cloned();
        let look = Look::of(app, session, place, &format!("both of {place}"), &all);
        let mut spans = look.spans(&all, 0, new.into_iter(), theme);
        spans.extend(gone.iter().map(|at| Span::new(at.start, at.end).color(theme.faint)));
        let struck = gone.iter().map(|at| (at.start, at.end, Some(theme.danger)));
        let words = rich(all, spans).strikes(struck).span_radius(5.0);
        let words = words.font(font).color(theme.text).wrap().wrap_anywhere().w_full();
        let words = selectable(words.text_highlights(first.map(change_at)), theme).key(MARKED);
        let place: Arc<str> = place.into();
        return el().key(both_key(&place)).w_full().cursor(Cursor::Text).role("group").child(words).on_press(
            move |_: &mut App, tx: &mut Tx| {
                let Some(point) = tx.press_point() else { return };
                let place = Arc::clone(&place);
                tx.text_offset_at(MARKED, point.window_x, point.window_y, move |app: &mut App, at, tx| {
                    app.write_in(&place, at, tx);
                });
            },
        );
    }
    let nothing = TextEdit::default();
    let edit = state.fields.get(place).unwrap_or(&nothing);
    let spans = Look::of(app, session, place, place, &edit.text).spans(&edit.text, 0, news(lit, &edit.text), theme);
    let (at, typed, read): (Arc<str>, Arc<str>, Arc<str>) = (place.into(), place.into(), place.into());
    let field = text_input(edit, font)
        .key(key(place))
        .w_full()
        .min_w(0.0)
        .wrap_anywhere()
        .color(theme.text)
        .placeholder(hint, theme.faint)
        .caret(theme.accent, theme.selection)
        .spans(spans)
        .text_highlights(news(lit, &edit.text).next().map(change_at))
        .span_radius(5.0)
        .return_inserts_newline(true)
        .no_focus_ring()
        .label(label.to_owned())
        .on_focus_change(move |app: &mut App, here: bool, _: &mut Tx| {
            if here {
                // Whoever writes in a text has all of it before them.
                app.cocreator.opened_up.insert(Arc::clone(&read));
                app.cocreator.writing = Some(Arc::clone(&read));
            } else if app.cocreator.writing.as_ref() == Some(&read) {
                app.cocreator.writing = None;
            }
        });
    let typed = move |app: &mut App, _: &mut Tx| app.typed_in(&typed);
    spelled(field, app, key(place), edit, move |app| app.cocreator.fields.get_mut(&at), typed)
}

/// What scrolls to the first of what was changed in a text, and what a text with its marks is called.
pub const CHANGE: &str = "the change";
const MARKED: &str = "marked words";

/// Something to scroll to where a change begins. There is nothing of it to see.
fn change_at(at: Range<usize>) -> TextHighlight {
    TextHighlight::new(at, Color::TRANSPARENT).key(CHANGE)
}

/// Where a place in a text with its marks is in the text as it stands. What is gone comes to where it was.
fn without_marks(lit: &Lit, now: &str, at: usize) -> usize {
    let before = lit.before.as_str().unwrap_or_default();
    let (mut seen, mut place) = (0, 0);
    for (bit, range) in lit.bits.iter() {
        let from = if *bit == Bit::Gone { before } else { now };
        let Some(words) = from.get(range.clone()) else { continue };
        let long = words.len() + usize::from(*bit == Bit::Gone && !words.ends_with(char::is_whitespace));
        if at < seen + long {
            return if *bit == Bit::Gone { place } else { range.start + (at - seen) };
        }
        seen += long;
        if *bit != Bit::Gone {
            place = range.end;
        }
    }
    now.len()
}

impl App {
    /// Has somebody write in a text that shows what was changed, from where they pressed.
    fn write_in(&mut self, place: &Arc<str>, at: Option<usize>, tx: &mut Tx) {
        let Some(session) = self.session().cloned() else { return };
        let lit = session.marks.iter().find(|lit| *lit.place == **place);
        let now = session.draft.text(place);
        let at = at.zip(lit).map(|(at, lit)| without_marks(lit, now, at));
        if let Some((edit, at)) = self.cocreator.fields.get_mut(place).zip(at)
            && edit.text.is_char_boundary(at)
        {
            edit.set_selection(at, at);
        }
        self.cocreator.writing = Some(Arc::clone(place));
        tx.focus_when_shown(key(place), false);
    }
}

/// A text while a model writes it, with what it is to take the place of under it.
///
/// Every line is a text of its own: only the last one grows, and laying a long one out anew for each
/// word takes longer than a frame has.
fn arriving(app: &App, says: &str, writing: &Writing, font: TextStyle, look: &Look) -> El {
    let theme = &app.look.theme;
    let new = writing.bits.iter().filter(|(bit, at)| *bit == Bit::New && says.get(at.clone()).is_some());
    let new: Vec<Range<usize>> = new.map(|(_, at)| at.clone()).collect();
    let last = new.last().cloned().unwrap_or(says.len()..says.len());
    let mut from = 0;
    let lines = says.split('\n').enumerate().map(|(n, line)| {
        let (start, end) = (from, from + line.len());
        from = end + 1;
        let is_in = |at: usize| (start..=end).contains(&at);
        let here = new.iter().map(|at| at.start.max(start)..at.end.min(end)).filter(|at| at.start < at.end);
        let new: Vec<_> = here.map(|at| at.start - start..at.end - start).collect();
        let spans = look.spans(line, start, new.iter().cloned(), theme);
        // A mark that closes further down makes something else of the lines before it.
        let mut print = DefaultHasher::new();
        format!("{spans:?}").hash(&mut print);
        let draw = |new: Vec<Range<usize>>| {
            let begins = new.last().filter(|_| is_in(last.start)).cloned();
            let words = rich(line, spans).span_radius(5.0);
            let words = words.text_highlights(begins.map(change_at));
            words.font(font).color(theme.text).wrap().wrap_anywhere().w_full().min_h(font.line_height)
        };
        let key = format!("line {n}");
        if is_in(last.end) && !writing.is_whole {
            return draw(new)
                .inline(last.end - start, InlineBox::new(17.0, 19.0).align(InlineAlign::Middle), {
                    row().justify_center().child(caret(app.still.get(), theme))
                })
                .key(key);
        }
        let same = (line, new.clone(), is_in(last.start), print.finish(), (app.look.revision, font.size.to_bits()));
        memo(key, same, || draw(new))
    });
    let lines = col().w_full().children(lines);
    let old = writing.instead_of.as_deref().map(|old| {
        text(old.to_owned()).font(font).color(theme.faint).opacity(0.75).wrap().wrap_anywhere().w_full().mt(8.0)
    });
    // It grows by itself, and nothing slides after it.
    col().w_full().child(lines).children(old).instant_changes()
}

/// Where it writes.
fn caret(still: bool, theme: &Theme) -> El {
    let glow = rune::Shadow { blur: 14.0, color: theme.accent, ..rune::Shadow::default() };
    let caret = el().w(9.0).h(19.0).radius(3.0).fill(theme.accent).box_shadow(glow);
    if still { caret } else { caret.looping(LoopSpec::sequence(Sequence::new(BREATHES).repeating())) }
}

const BREATHES: &[Beat] = &[Beat::new(0.0).opacity(1.0), Beat::new(0.55).opacity(0.45), Beat::new(1.1).opacity(1.0)];

/// Three dots that hop, for something that is being worked on.
pub fn dots(still: bool, color: Color) -> El {
    const HOPS: [&[Beat]; 3] = [
        &[
            Beat::new(0.0).opacity(0.35),
            Beat::new(0.33).opacity(1.0),
            Beat::new(0.66).opacity(0.35),
            Beat::new(1.1).opacity(0.35),
        ],
        &[
            Beat::new(0.0).opacity(0.35),
            Beat::new(0.14).opacity(0.35),
            Beat::new(0.47).opacity(1.0),
            Beat::new(0.8).opacity(0.35),
            Beat::new(1.1).opacity(0.35),
        ],
        &[
            Beat::new(0.0).opacity(0.35),
            Beat::new(0.28).opacity(0.35),
            Beat::new(0.61).opacity(1.0),
            Beat::new(0.94).opacity(0.35),
            Beat::new(1.1).opacity(0.35),
        ],
    ];
    let dot = |hops: &'static [Beat]| {
        let dot = el().w(5.0).h(5.0).radius(2.5).fill(color);
        if still { dot.opacity(0.7) } else { dot.looping(LoopSpec::sequence(Sequence::new(hops).repeating())) }
    };
    row().items_center().gap(3.0).children(HOPS.map(dot))
}

/// Whether something is written into this place, or into a part of it, right now.
pub fn is_written(session: &Session, begins: &str) -> bool {
    let writing = session.live.as_ref().and_then(|live| live.writing.as_ref());
    writing.and_then(|writing| writing.place.as_deref()).is_some_and(|place| place.starts_with(begins))
}

/// Says so.
pub fn writing(still: bool, theme: &Theme) -> El {
    let words = text("Writing").font(body(13.0, 500.0)).color(theme.accent).nowrap();
    row().key("writing").items_center().gap(8.0).child(dots(still, theme.accent)).child(words)
}

/// How a change can be seen beside what was there before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum See {
    /// There is nothing to see: nothing was there, or nothing of it is gone.
    No,
    /// By a sign.
    Sign,
    /// By a sign with a word to it.
    Words,
}

impl See {
    pub fn of(shows: bool, width: f32) -> Self {
        match shows {
            false => Self::No,
            true if width < ROOMY => Self::Sign,
            true => Self::Words,
        }
    }
}

/// Takes a change back, brings it back again, and shows what was there before.
pub struct Marks {
    undo: El,
    before: Option<El>,
}

impl Marks {
    /// For the end of a line, where the eye finds the one that is always there down the whole card.
    fn at_the_end(self) -> El {
        row().key("marks").items_center().gap(6.0).children(self.before).child(self.undo)
    }

    fn at_the_start(self) -> El {
        row().key("marks").items_center().gap(4.0).child(self.undo).children(self.before)
    }
}

/// The same at the end of a line.
pub fn marks(app: &App, touched: &Touched, place: &str, see: See) -> Option<El> {
    marks_of(app, touched, place, see).map(Marks::at_the_end)
}

pub fn marks_of(app: &App, touched: &Touched, place: &str, see: See) -> Option<Marks> {
    if !touched.is_any() {
        return None;
    }
    let theme = &app.look.theme;
    let pill = |sign, label: &'static str, edits: &[u32], work: fn(Vec<u32>) -> Work| {
        let edits = edits.to_vec();
        row()
            .key("undo")
            .h(30.0)
            .items_center()
            .gap(7.0)
            .pl(9.0)
            .pr(12.0)
            .radius(15.0)
            .fill(theme.background.alpha(0.6))
            .border(1.0, theme.line_strong)
            .hover_border(theme.accent)
            .hover_motion(QUICK, QUICK)
            .cursor(Cursor::Pointer)
            .label_static(label)
            .on_press(move |app: &mut App, _: &mut Tx| app.redraft(work(edits.clone())))
            .child(icon(sign, icons::SMALL, theme.text))
            .child(text(label).font(body(13.0, 500.0)).color(theme.text).nowrap())
    };
    let undo = if touched.edits.is_empty() {
        pill(&icons::REDO, "Put back", &touched.undone, Work::PutBack)
    } else {
        pill(&icons::UNDO, "Undo", &touched.edits, Work::TakeBack)
    };
    let shown = (see != See::No && !touched.edits.is_empty()).then(|| {
        let kind = app.session().map_or(Kind::Card, |session| session.kind);
        let on = app.cocreator.shows_before(kind, place);
        let label = if on { "Hide before" } else { "Show before" };
        let sign = if on { &icons::EYE_OFF } else { &icons::EYE };
        let place: Arc<str> = place.into();
        let button = if see == See::Words {
            bare(sign, label, theme)
        } else {
            el().size(30.0, 30.0)
                .center()
                .radius(15.0)
                .hover_group()
                .hover_fill(theme.hover)
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .label_static(label)
                .help(label)
                .child(icon(sign, icons::SMALL, theme.muted).group_color(theme.text))
        };
        button.key("before").on_press(move |app: &mut App, _: &mut Tx| {
            if !app.cocreator.before.remove(&place) {
                app.cocreator.before.insert(Arc::clone(&place));
            }
        })
    });
    Some(Marks { undo, before: shown })
}

/// A sign and a word with nothing around them.
pub fn bare(sign: &'static rune::Icon, label: impl Into<std::borrow::Cow<'static, str>>, theme: &Theme) -> El {
    let label = label.into();
    row()
        .h(30.0)
        .items_center()
        .gap(7.0)
        .hover_group()
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .label(label.to_string())
        .child(icon(sign, icons::SMALL, theme.muted).group_color(theme.text))
        .child(text(label).font(body(13.0, 400.0)).color(theme.muted).group_color(theme.text).nowrap())
}

/// How a card is laid out: the names of its parts stand in a margin beside them, if there is room for one.
#[derive(Clone, Copy)]
pub struct Page {
    /// How wide its texts are.
    pub words: f32,
    pub margin: bool,
    /// The character's own colour. What the Co-Creator does to the card keeps the app's.
    pub own: Tint,
}

impl Page {
    pub fn of(session: &Session, width: f32, theme: &Theme) -> Self {
        let aura = &session.who.colors.aura;
        let own = if aura.is_empty() { theme.character } else { tint(aura) };
        let room = width - 2.0 * PAD[0];
        let margin = room - NAMES - BESIDE >= LEAST;
        Self { words: if margin { room - NAMES - BESIDE } else { room }, margin, own }
    }

    /// Behind the card, and behind what is new on it or was gone to.
    pub fn ground(&self, lit: bool, theme: &Theme) -> Color {
        if lit { theme.character.at(0.232, 0.038, 1.0) } else { self.own.at(0.182, 0.018, 1.0) }
    }

    /// Between two parts.
    pub fn line(&self) -> Color {
        self.own.at(0.66, 0.05, 0.2)
    }

    /// What the names are written in.
    pub fn ink(&self) -> Color {
        self.own.at(0.82, 0.09, 1.0)
    }

    /// Something beside the parts, with a few words in the margin.
    pub fn aside(&self, words: &'static str, inside: El, theme: &Theme) -> El {
        let words = text(words).font(body(13.0, 500.0)).color(theme.muted);
        if self.margin {
            let words = el().w(NAMES).pt(4.0).child(words.wrap());
            return row().w_full().items_start().gap(BESIDE).child(words).child(inside.grow(1.0).min_w(0.0));
        }
        col().w_full().gap(10.0).child(words.nowrap()).child(inside)
    }
}

/// A part of the card: its name, what is good to know about it, and what it says.
#[derive(Default)]
pub struct Part {
    pub key: String,
    pub name: String,
    /// Nothing of it was there before.
    pub new: bool,
    pub written: bool,
    /// Somebody was led to it.
    pub led: bool,
    /// A line each.
    pub about: Vec<String>,
    /// Empties it.
    pub empties: Option<El>,
    /// What else can be done with it.
    pub tools: Option<El>,
    pub marks: Option<Marks>,
}

impl Part {
    /// With what it says. Its name stays in sight for as long as any of that is, however long it is.
    pub fn draw(self, inside: El, page: &Page, still: bool, theme: &Theme) -> El {
        let ground = page.ground(self.new || self.led, theme);
        let font = |size: f32| TextStyle { line_height: size * 1.16, tracking: -0.35, ..display(size, 750.0) };
        let said = body(12.5, 400.0);
        let states = [self.new.then(|| new_tag(theme)), self.written.then(|| writing(still, theme))];
        let states = states.into_iter().flatten();
        let inside = col().w_full().min_w(0.0).child(inside);
        let whole = |head: El| {
            let part = if page.margin { row().items_start().gap(BESIDE).py(PAD[1]) } else { col().pt(1.0).pb(PAD[1]) };
            let part = part.key(self.key).w_full().px(PAD[0]).fill(ground).hover_group();
            part.border_sides([1.0, 0.0, 0.0, 0.0], page.line()).child(head)
        };
        if page.margin {
            let name = text(self.name).font(font(21.0)).color(page.ink()).wrap().w_full();
            let last = self.about.len().saturating_sub(1);
            let mut empties = self.empties;
            let mut about: Vec<El> = Vec::new();
            for (n, line) in self.about.into_iter().enumerate() {
                let line = text(line).font(said).color(theme.muted).wrap().shrink().min_w(0.0);
                let line = row().w_full().min_h(20.0).items_center().gap(4.0).child(line);
                about.push(if n == last { line.children(empties.take()) } else { line });
            }
            let about = (!about.is_empty()).then(|| col().w_full().children(about));
            let head = col()
                .key("its name")
                .w(NAMES)
                .sticky_top(PAD[1])
                .gap(7.0)
                .child(name)
                .children(states.map(|state| row().child(state)));
            let head = head.children(about).children(self.tools).children(self.marks.map(Marks::at_the_start));
            return whole(head).child(inside.grow(1.0).flex_basis(0.0));
        }
        let name = text(self.name).font(font(19.0)).color(page.ink()).nowrap();
        // Beside what can be done there is only room for one of them.
        let lines = if self.marks.is_some() { 1 } else { self.about.len() };
        let about = self.about.into_iter().take(lines).collect::<Vec<_>>().join(" · ");
        let about = text(about).font(said).color(theme.muted).truncate().shrink().min_w(0.0);
        let head = row().w_full().min_h(30.0).items_center().gap(10.0).child(name).children(states).child(about);
        let head = head.children(self.empties).child(el().grow(1.0)).children(self.marks.map(Marks::at_the_end));
        // What scrolls under it must not be seen through it.
        let head = col().w_full().pt(14.0).pb(8.0).gap(8.0).fill(ground).sticky_top(0.0).child(head);
        whole(head.children(self.tools)).child(inside)
    }
}

/// So many of them, as somebody says it.
pub fn so_many(many: usize, one: &str, more: &str) -> String {
    if many == 1 { format!("1 {one}") } else { format!("{} {more}", crate::inspect::grouped(many as u64)) }
}

/// A small button over a text that is only there under the pointer.
pub fn tool(sign: &'static rune::Icon, label: &'static str, help: &'static str, theme: &Theme) -> El {
    el().w(24.0)
        .h(20.0)
        .center()
        .radius(10.0)
        .hover_fill(theme.hover)
        .cursor(Cursor::Pointer)
        .label_static(label)
        .help(help)
        .group_opacity(0.0, 1.0)
        .group_motion(QUICK, QUICK)
        .child(icon(sign, icons::TINY, theme.faint))
}

/// Empties a text, once it was pressed a second time.
pub fn empties(app: &App, place: &str, what: &str, theme: &Theme) -> El {
    let armed = Armed::Place(place.into());
    let is_armed = app.cocreator.armed.as_ref() == Some(&armed);
    let (at, what) = (place.to_owned(), what.to_owned());
    let press = move |app: &mut App, _: &mut Tx| {
        if app.cocreator.armed.as_ref() == Some(&armed) {
            app.disarm_creation();
            app.redraft(Work::Change { what: what.clone(), to: vec![(at.clone(), Value::Null)] });
        } else {
            app.cocreator.armed = Some(armed.clone());
        }
    };
    let button = if is_armed {
        let words = text("Click again").font(body(11.5, 400.0)).color(theme.danger).nowrap();
        row()
            .h(20.0)
            .items_center()
            .px(8.0)
            .radius(10.0)
            .fill(theme.danger_soft)
            .label_static("Click again to empty it")
            .child(words)
    } else {
        tool(&icons::CLOSE, "Empty it", "Empty it", theme)
    };
    disarms(button.key("empties").cursor(Cursor::Pointer).on_press(press), App::disarm_creation)
}

/// A text of the card with its name. `first` is said about it before anything else is.
pub fn part(
    app: &App,
    session: &Session,
    (place, name): (&str, &str),
    hint: &'static str,
    (first, tools): (Option<String>, Option<El>),
    page: &Page,
) -> El {
    let theme = &app.look.theme;
    let touched = Touched::of(session, place);
    let says = session.draft.text(place);
    let written = is_written(session, place);
    let lit = session.marks.iter().find(|lit| *lit.place == *place);
    let shows = lit.is_some_and(|lit| !lit.is_new() && lit.bits.iter().any(|(bit, _)| *bit == Bit::Gone));
    let weight = session.weight(place).map(|tokens| so_many(tokens, "token", "tokens"));
    let words = words(app, session, place, name, PROSE, hint);
    let folded = says.len() > LONG && touched.edits.is_empty() && !written && !app.cocreator.opened_up.contains(place);
    let words = if folded {
        let at: Arc<str> = place.into();
        let more = bare(&icons::CHEVRON_DOWN, "Read it all", theme).key("read it all");
        let more = more.on_press(move |app: &mut App, _: &mut Tx| _ = app.cocreator.opened_up.insert(Arc::clone(&at)));
        let some = col().w_full().h(LINES * PROSE.line_height).clip_y().mask_fade_y(0.0, 0.25).child(words);
        col().w_full().child(some).child(row().child(more))
    } else {
        words
    };
    let part = Part {
        key: format!("part {place}"),
        name: name.to_owned(),
        new: touched.new,
        written,
        led: app.cocreator.led.as_deref() == Some(place),
        about: first.into_iter().chain(weight).collect(),
        empties: (!says.is_empty() && !written).then(|| empties(app, place, name, theme)),
        tools,
        marks: marks_of(app, &touched, place, if shows { See::Sign } else { See::No }),
    };
    part.draw(words, page, app.still.get(), theme)
}
