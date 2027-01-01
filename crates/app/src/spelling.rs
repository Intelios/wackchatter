//! Marks what is misspelled wherever somebody writes, and offers what they may have meant.
//!
//! What is wrong is found by [`wackspell`], a line at a time: red is no word at all, amber is one in the wrong place. A
//! line that was checked is remembered, so that a key costs the line it is in and no more. What is too long for a frame
//! is checked on another thread, and until that is done everything stands as it did. The word somebody is typing isn't
//! marked before they are through with it.
//!
//! A field that is [`spelled`] says how to get at its text and what to do when that has changed, because a word that is
//! put in from the menu changes it like a key does. What somebody typed and what they meant is noted then, and also
//! when they put a marked word right themselves. Nothing is marked until the engine knows the words of the library
//! ([`Vocabulary`]), or while nobody wants to know.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use rune::{El, InputPress, Mods, PointerPress, PopupItem, PopupMenu, TextDecoration, TextEdit, Tx, Waker};
use wackchatter_engine::{Command, Spell, Vocabulary};
use wackspell::split::{What, lines, pieces};
use wackspell::{Kind, Mark, Speller, between};

use crate::app::{App, timers};
use crate::menu::{ADD_WORD, GUESS, LEAVE_IT, NO_GUESSES};

/// How much is checked while a frame waits for it, in bytes. That takes less than a millisecond.
const AT_ONCE: usize = 4_000;
/// How long somebody has to stop before the word they are in is marked, in seconds.
const PAUSE: f64 = 1.0;
/// How much is remembered of lines, in bytes, and how many fields are.
const HELD: usize = 2_000_000;
const FIELDS: usize = 60;

/// Everything that is known of what somebody writes.
#[derive(Default)]
pub struct Spelling {
    wake: Option<Waker>,
    fields: RefCell<HashMap<String, Field>>,
    lines: RefCell<Lines>,
    /// How often everything was drawn.
    turn: Cell<u64>,
    typing: Option<Typing>,
    /// What the menu that is open is about.
    asked: Option<Asked>,
    /// What somebody typed and meant, until the engine is told.
    noted: RefCell<Vec<[String; 2]>>,
}

/// Where somebody typed last, in which field, and until when they may go on with the word that is there.
struct Typing {
    key: String,
    place: usize,
    until: f64,
}

/// What is wrong in a line by the vocabulary with this number.
#[derive(Clone)]
struct Checked {
    marks: Arc<[Mark]>,
    by: u64,
}

impl Checked {
    fn new(line: &str, vocabulary: &Vocabulary) -> Self {
        Self { marks: Speller::english().check(line, &vocabulary.own).into(), by: vocabulary.number }
    }
}

/// Every line that was checked.
#[derive(Default)]
struct Lines {
    known: HashMap<Arc<str>, Checked>,
    held: usize,
    /// How much was checked while this frame waited.
    spent: usize,
    crew: OnceCell<Crew>,
    /// What the others are at.
    asked: HashSet<Arc<str>>,
}

/// Checks on a thread of its own what there is no time for in a frame.
struct Crew {
    queue: Sender<(Arc<str>, Arc<Vocabulary>)>,
    done: Receiver<(Arc<str>, Checked)>,
}

impl Crew {
    fn new(wake: Option<Waker>) -> Self {
        let ((queue, lines), (tell, done)) = (channel::<(Arc<str>, Arc<Vocabulary>)>(), channel());
        let work = move || {
            while let Ok(first) = lines.recv() {
                for (line, vocabulary) in std::iter::once(first).chain(lines.try_iter()) {
                    let checked = Checked::new(&line, &vocabulary);
                    if tell.send((line, checked)).is_err() {
                        return;
                    }
                }
                if let Some(wake) = &wake {
                    wake();
                }
            }
        };
        // Without the thread nobody hears of what is too long, and that is all.
        let _ = std::thread::Builder::new().name("marks".into()).spawn(work);
        Self { queue, done }
    }
}

impl Lines {
    /// What is wrong in a line, if that is known or there is time to look.
    fn of(&mut self, line: &str, vocabulary: &Arc<Vocabulary>, wake: Option<&Waker>) -> Option<Arc<[Mark]>> {
        if let Some(checked) = self.known.get(line).filter(|checked| checked.by == vocabulary.number) {
            return Some(Arc::clone(&checked.marks));
        }
        if self.asked.contains(line) {
            return None;
        }
        if self.spent + line.len() > AT_ONCE {
            let line: Arc<str> = line.into();
            let crew = self.crew.get_or_init(|| Crew::new(wake.cloned()));
            let _ = crew.queue.send((Arc::clone(&line), Arc::clone(vocabulary)));
            self.asked.insert(line);
            return None;
        }
        self.spent += line.len();
        let checked = Checked::new(line, vocabulary);
        let marks = Arc::clone(&checked.marks);
        self.keep(line.into(), checked);
        Some(marks)
    }

    fn keep(&mut self, line: Arc<str>, checked: Checked) {
        if self.held > HELD {
            self.known.clear();
            self.held = 0;
        }
        let long = line.len();
        if self.known.insert(line, checked).is_none() {
            self.held += long;
        }
    }

    /// Takes in what was checked elsewhere, and says whether there was anything.
    fn poll(&mut self) -> bool {
        let Some(crew) = self.crew.get() else { return false };
        let done: Vec<_> = crew.done.try_iter().collect();
        let any = !done.is_empty();
        for (line, checked) in done {
            self.asked.remove(&line);
            self.keep(line, checked);
        }
        any
    }
}

/// A field as it was drawn last.
#[derive(Default)]
struct Field {
    text: String,
    marks: Vec<Mark>,
    /// The vocabulary all of it was checked with, or 0.
    by: u64,
    /// The mark of the word somebody is in, which isn't to be seen.
    hidden: Option<usize>,
    /// A press on an underline, until it turns into a click or a selection.
    pressed: Option<(Mark, PointerPress)>,
    fixing: Option<Fixing>,
    seen: u64,
}

/// A marked word that somebody is changing, and where it begins.
struct Fixing {
    typed: String,
    at: usize,
}

/// A marked word that somebody asked about.
struct Asked {
    key: String,
    at: Range<usize>,
    word: String,
    guesses: Vec<String>,
    /// It, with the word before and the one after.
    three: [String; 3],
}

/// A click must land on a letter. The context menu also works at either end of the word.
enum Hit {
    Click(Mark),
    Menu(usize),
}

/// How much is the same at the beginning of two texts, and how much at their ends.
fn same(old: &str, new: &str) -> [usize; 2] {
    let most = old.len().min(new.len());
    let before = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b).count();
    let after = old.bytes().rev().zip(new.bytes().rev()).take(most - before).take_while(|(a, b)| a == b).count();
    [before, after]
}

/// The word that begins here, or nothing.
fn word_at(text: &str, at: usize) -> &str {
    let line = text.get(at..).and_then(|rest| rest.split('\n').next()).unwrap_or_default();
    let first = pieces(line).into_iter().next().filter(|piece| piece.what == What::Word && piece.at.start == 0);
    first.map_or("", |piece| &line[piece.at])
}

fn moved(mark: &Mark, by: usize) -> Mark {
    Mark { at: by + mark.at.start..by + mark.at.end, kind: mark.kind }
}

fn is_at(mark: &Mark, place: usize) -> bool {
    (mark.at.start..=mark.at.end).contains(&place)
}

impl Field {
    fn under_pointer(&self, press: &InputPress) -> Option<(Mark, PointerPress)> {
        if press.clicks() != 1 || press.mods() != Mods::NONE {
            return None;
        }
        // Between two letters there may be no glyph under the pointer. Only trust a caret
        // strictly inside the word then, since a click in empty space can snap to either end.
        let place = press.glyph_offset().or(press.offset())?;
        let hit = |mark: &Mark| mark.at.contains(&place) && (press.glyph_offset().is_some() || place > mark.at.start);
        let (n, mark) = self.marks.iter().enumerate().find(|(_, mark)| hit(mark))?;
        (self.hidden != Some(n)).then(|| (mark.clone(), press.point()))
    }

    /// Moves everything that is known along to what the text is now.
    fn becomes(&mut self, text: &str) {
        let [before, after] = same(&self.text, text);
        let (was, is) = (self.text.len() - after, text.len() - after);
        self.marks.retain_mut(|mark| {
            let behind = mark.at.start >= was && mark.at.end > before;
            if behind {
                mark.at = mark.at.start - was + is..mark.at.end - was + is;
            }
            behind || mark.at.end <= before
        });
        if let Some(fixing) = &mut self.fixing {
            if was <= fixing.at && before < fixing.at {
                fixing.at = fixing.at - was + is;
            } else if before < fixing.at {
                self.fixing = None;
            }
        }
        text.clone_into(&mut self.text);
        (self.by, self.hidden, self.pressed) = (0, None, None);
    }

    /// Looks whether somebody begins to change a marked word with this, and doesn't only go on after it.
    fn begins_to_fix(&mut self, text: &str) {
        let [before, after] = same(&self.text, text);
        let was = self.text.len() - after;
        let mark = self.marks.iter().enumerate().find(|(n, mark)| {
            let goes_on = before == mark.at.end && was == before;
            before <= mark.at.end && was >= mark.at.start && !goes_on && self.hidden != Some(*n)
        });
        if let (None, Some((_, mark))) = (&self.fixing, mark) {
            self.fixing = Some(Fixing { typed: self.text[mark.at.clone()].to_owned(), at: mark.at.start });
        }
    }

    /// What somebody typed and what they made of it, once they are through with it: with the caret elsewhere, or
    /// nowhere.
    fn fixed(&mut self, caret: Option<usize>, vocabulary: &Vocabulary) -> Option<[String; 2]> {
        let fixing = self.fixing.as_ref()?;
        let word = word_at(&self.text, fixing.at);
        if caret.is_some_and(|caret| (fixing.at..=fixing.at + word.len()).contains(&caret)) {
            return None;
        }
        let speller = Speller::english();
        let right = || speller.check(word, &vocabulary.own).iter().all(|mark| mark.kind != Kind::Misspelled);
        let fixed = !word.is_empty() && speller.is_slip(&fixing.typed, word) && right();
        let both = fixed.then(|| [fixing.typed.clone(), word.to_owned()]);
        self.fixing = None;
        both
    }

    /// Finds what is wrong line by line, as far as there is time for it.
    fn check(&mut self, known: &mut Lines, vocabulary: &Arc<Vocabulary>, wake: Option<&Waker>) {
        let mut before = std::mem::take(&mut self.marks).into_iter().peekable();
        self.by = vocabulary.number;
        for at in lines(&self.text) {
            let old = std::iter::from_fn(|| before.next_if(|mark| mark.at.end <= at.end));
            match known.of(&self.text[at.clone()], vocabulary, wake) {
                Some(marks) => {
                    old.for_each(drop);
                    self.marks.extend(marks.iter().map(|mark| moved(mark, at.start)));
                }
                // Until somebody got to it, it is as it was.
                None => {
                    self.marks.extend(old);
                    self.by = 0;
                }
            }
        }
    }
}

impl Spelling {
    pub fn start(&mut self, wake: Waker) {
        self.wake = Some(wake);
    }

    /// Everything is about to be drawn.
    pub fn begin(&self) {
        let turn = self.turn.get();
        self.turn.set(turn + 1);
        self.lines.borrow_mut().spent = 0;
        let mut fields = self.fields.borrow_mut();
        if fields.len() > FIELDS {
            fields.retain(|_, field| field.seen == turn);
        }
    }

    /// What is wrong in a field, as far as that is known, without the word somebody is typing.
    fn marks(&self, key: &str, edit: &TextEdit, vocabulary: &Arc<Vocabulary>) -> Vec<Mark> {
        let mut fields = self.fields.borrow_mut();
        if !fields.contains_key(key) {
            fields.insert(key.to_owned(), Field::default());
        }
        let Some(field) = fields.get_mut(key) else { return Vec::new() };
        field.seen = self.turn.get();
        if field.text != edit.text {
            // Nobody typed that. What was here was sent, or something else is in it now.
            self.noted.borrow_mut().extend(field.fixed(None, vocabulary));
            field.becomes(&edit.text);
        }
        if field.by != vocabulary.number {
            field.check(&mut self.lines.borrow_mut(), vocabulary, self.wake.as_ref());
        }
        let typing = self.typing.as_ref().filter(|typing| edit.focused && typing.key == key);
        let in_it = |mark: &Mark, typing: &Typing| is_at(mark, typing.place) && is_at(mark, edit.focus);
        field.hidden = typing.and_then(|typing| field.marks.iter().position(|mark| in_it(mark, typing)));
        let shown = field.marks.iter().enumerate().filter(|(n, _)| field.hidden != Some(*n));
        shown.map(|(_, mark)| mark.clone()).collect()
    }
}

#[cfg(test)]
impl Spelling {
    /// The fields that are on screen.
    pub fn fields(&self) -> Vec<String> {
        let fields = self.fields.borrow();
        fields.iter().filter(|(_, field)| field.seen == self.turn.get()).map(|(key, _)| key.clone()).collect()
    }

    /// What is marked in a field where somebody sees it.
    pub fn seen(&self, key: &str) -> Vec<(String, Kind)> {
        let fields = self.fields.borrow();
        let Some(field) = fields.get(key).filter(|field| field.seen == self.turn.get()) else { return Vec::new() };
        let shown = field.marks.iter().enumerate().filter(|(n, _)| field.hidden != Some(*n));
        shown.map(|(_, mark)| (field.text[mark.at.clone()].to_owned(), mark.kind)).collect()
    }
}

impl App {
    /// Marks the word somebody stopped in, and tells the engine what they put right.
    pub fn follow_spelling(&mut self, tx: &mut Tx) -> bool {
        let state = &mut self.spelling;
        let mut changed = state.lines.get_mut().poll();
        if let Some(typing) = state.typing.take() {
            let field = state.fields.get_mut().get_mut(&typing.key);
            if tx.clock() < typing.until {
                tx.wake_at_key(timers::SPELLING, typing.until);
                state.typing = Some(typing);
            } else if let (Some(field), Some(vocabulary)) = (field, &self.view.vocabulary) {
                state.noted.get_mut().extend(field.fixed(None, vocabulary));
                changed |= field.hidden.is_some();
            }
        }
        for [typed, meant] in state.noted.take() {
            self.send(Command::Spelling(Spell::Meant { typed, meant }));
        }
        changed
    }

    /// Somebody typed in this field. This is in it now, with the caret here.
    fn typed_in_field(&mut self, key: &str, text: &str, caret: usize, tx: &mut Tx) {
        let until = tx.clock() + PAUSE;
        self.spelling.typing = Some(Typing { key: key.to_owned(), place: caret, until });
        tx.wake_at_key(timers::SPELLING, until);
        let Some(vocabulary) = &self.view.vocabulary else { return };
        if let Some(field) = self.spelling.fields.get_mut().get_mut(key) {
            field.begins_to_fix(text);
            field.becomes(text);
            self.spelling.noted.get_mut().extend(field.fixed(Some(caret), vocabulary));
        }
    }

    /// Offers corrections on their own for a click, or above the usual field actions for a right click.
    fn offer_words(
        &mut self,
        key: &str,
        of: impl Fn(&mut App) -> Option<&mut TextEdit>,
        hit: Hit,
    ) -> Option<PopupMenu> {
        self.spelling.asked = None;
        let vocabulary = self.view.vocabulary.clone()?;
        let (Mark { at, kind }, menu) = match hit {
            Hit::Click(mark) => (mark, None),
            Hit::Menu(place) => {
                let field = self.spelling.fields.get_mut().get(key)?;
                (field.marks.iter().find(|mark| is_at(mark, place))?.clone(), Some(place))
            }
        };
        let edit = of(self)?;
        let (from, to) = edit.range();
        // What somebody selected themselves is what the menu is about.
        if from != to && (menu.is_none() || (from..to) != at) {
            return None;
        }
        let line = lines(&edit.text).into_iter().find(|line| line.start <= at.start && at.end <= line.end)?;
        let (text, inside) = (&edit.text[line.clone()], at.start - line.start..at.end - line.start);
        let guesses = Speller::english().suggest(text, &inside, &vocabulary.own);
        let (word, three) = (edit.text[at.clone()].to_owned(), between(text, &inside).map(str::to_owned));
        let mut offers = PopupMenu::new();
        if guesses.is_empty() {
            offers = offers.item(PopupItem::new(NO_GUESSES, "No suggestions").enabled(false));
        }
        let words = guesses.iter().enumerate().map(|(n, guess)| PopupItem::new(format!("{GUESS}{n}"), guess));
        offers = offers.items(words).separator().item(match kind {
            Kind::Misspelled => PopupItem::new(ADD_WORD, "Add to dictionary"),
            Kind::WrongWord => PopupItem::new(LEAVE_IT, "Leave it"),
        });
        if let Some(place) = menu {
            // Right beside the word somebody may have wanted to paste something, and not to be rid of it.
            let selected = from < to || at.start < place && place < at.end;
            if selected {
                edit.set_selection(at.start, at.end);
            }
            // What Rune offers was put together before the word was selected.
            let always = [("cut", "Cut", selected), ("copy", "Copy", selected), ("paste", "Paste", true)];
            offers = offers.separator().items(always.map(|(id, name, can)| PopupItem::new(id, name).enabled(can)));
        }
        self.spelling.asked = Some(Asked { key: key.to_owned(), at, word, guesses, three });
        Some(offers)
    }

    fn pick_word(
        &mut self,
        key: &str,
        id: &str,
        of: impl Fn(&mut App) -> Option<&mut TextEdit>,
        changed: impl Fn(&mut App, &mut Tx),
        tx: &mut Tx,
    ) {
        let asked = self.spelling.asked.take().filter(|asked| asked.key == key);
        let Some(Asked { at, word, mut guesses, three, .. }) = asked else { return };
        if id == ADD_WORD {
            return self.send(Command::Spelling(Spell::Add(word)));
        }
        if id == LEAVE_IT {
            return self.send(Command::Spelling(Spell::Leave(three)));
        }
        let guess = id.strip_prefix(GUESS).and_then(|n| n.parse::<usize>().ok()).filter(|n| *n < guesses.len());
        let Some(meant) = guess.map(|n| guesses.swap_remove(n)) else { return };
        let Some(edit) = of(self).filter(|edit| edit.text.get(at.clone()) == Some(&word)) else { return };
        edit.set_selection(at.start, at.end);
        // One step back brings theirs back.
        edit.paste(&meant);
        let text = edit.text.clone();
        if let Some(field) = self.spelling.fields.get_mut().get_mut(key) {
            field.fixing = None;
            field.becomes(&text);
        }
        changed(self, tx);
        self.send(Command::Spelling(Spell::Meant { typed: word, meant }));
    }
}

/// Has somebody look after the words in a field. `of` finds its text in the app, and `changed` is what comes of it when
/// there is something else in it.
pub fn spelled(
    field: El,
    app: &App,
    key: impl Into<Arc<str>>,
    edit: &TextEdit,
    of: impl Fn(&mut App) -> Option<&mut TextEdit> + Clone + 'static,
    changed: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    let key = key.into();
    let field = {
        let (key, of, changed) = (Arc::clone(&key), of.clone(), changed.clone());
        field.on_edit_opt(of.clone()).on_input_change(move |app: &mut App, tx: &mut Tx| {
            if let Some((text, caret)) = of(app).map(|edit| (edit.text.clone(), edit.focus)) {
                app.typed_in_field(&key, &text, caret, tx);
            }
            changed(app, tx);
        })
    };
    let Some(vocabulary) = &app.view.vocabulary else { return field };
    let theme = &app.look.theme;
    let wavy = |mark: Mark| {
        let color = if mark.kind == Kind::Misspelled { theme.danger } else { theme.odd };
        TextDecoration::underline(mark.at).wavy().color(color).offset(4.0)
    };
    let marks = app.spelling.marks(&key, edit, vocabulary);
    let field = if marks.is_empty() {
        field
    } else {
        let (down, up, of, changed) = (Arc::clone(&key), Arc::clone(&key), of.clone(), changed.clone());
        field
            .on_input_press(move |app: &mut App, press, _| {
                if let Some(field) = app.spelling.fields.get_mut().get_mut(&*down) {
                    field.pressed = field.under_pointer(press);
                }
                // Let Rune place the caret and drag out a selection as usual.
                false
            })
            .on_pressing_change(move |app: &mut App, held, tx| {
                if held {
                    return;
                }
                let pressed = app.spelling.fields.get_mut().get_mut(&*up).and_then(|field| field.pressed.take());
                let Some((mark, point)) = pressed else { return };
                let Some(menu) = app.offer_words(&up, &of, Hit::Click(mark)) else { return };
                let (key, of, changed) = (Arc::clone(&up), of.clone(), changed.clone());
                tx.popup_menu(menu, point, move |app: &mut App, picked, tx| {
                    if let Some(id) = picked {
                        app.pick_word(&key, id, &of, &changed, tx);
                    }
                });
            })
    };
    let (asks, finds) = (Arc::clone(&key), of.clone());
    field.text_decorations(marks.into_iter().map(wavy)).field_menu(
        move |app: &mut App, about, menu| {
            let place = about.hit_offset().unwrap_or(about.caret());
            app.offer_words(&asks, &finds, Hit::Menu(place)).unwrap_or(menu)
        },
        move |app: &mut App, id, _, tx: &mut Tx| app.pick_word(&key, id, &of, &changed, tx),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(at: Range<usize>) -> Mark {
        Mark { at, kind: Kind::Misspelled }
    }

    fn field(text: &str, marks: impl IntoIterator<Item = Mark>) -> Field {
        Field { text: text.into(), marks: marks.into_iter().collect(), ..Field::default() }
    }

    #[test]
    fn marks_stay_with_their_words() {
        let mut one = field("teh cat adn dog", [mark(0..3), mark(8..11)]);
        one.becomes("teh big cat adn dog");
        assert_eq!(one.marks, [mark(0..3), mark(12..15)]);
        one.becomes("teh big cat and dog");
        assert_eq!(one.marks, [mark(0..3)], "nothing is known of what was changed");
        one.becomes("so teh big cat and dog");
        assert_eq!(one.marks, [mark(3..6)]);
        one.becomes("");
        assert!(one.marks.is_empty());
        let mut one = field("ééé teh", [mark(7..10)]);
        one.becomes("éèé teh");
        assert_eq!(one.marks, [mark(7..10)]);
    }

    #[test]
    fn what_is_too_long_is_checked_elsewhere() {
        let vocabulary = Arc::new(Vocabulary { number: 1, ..Vocabulary::default() });
        let (tell, woken) = channel();
        let tell = std::sync::Mutex::new(tell);
        let wake: Waker = Arc::new(move || _ = tell.lock().unwrap().send(()));
        let long = format!("{}teh end\n", "a long story ".repeat(400));
        let mut one = field(&format!("teh start\n{long}adn more"), []);
        let last = "teh start\n".len() + long.len();
        let mut known = Lines::default();
        one.check(&mut known, &vocabulary, Some(&wake));
        assert_eq!((&*one.marks, one.by), (&[mark(0..3), mark(last..last + 3)][..], 0));
        woken.recv_timeout(std::time::Duration::from_secs(20)).unwrap();
        assert!(known.poll() && known.asked.is_empty());
        one.check(&mut known, &vocabulary, Some(&wake));
        let middle = last - "teh end\n".len();
        assert_eq!((&*one.marks, one.by), (&[mark(0..3), mark(middle..middle + 3), mark(last..last + 3)][..], 1));
        // The next key is in the last line, and the long one doesn't have to be looked at again.
        known.spent = 0;
        one.becomes(&format!("{}!", one.text));
        one.check(&mut known, &vocabulary, Some(&wake));
        assert_eq!((one.marks.len(), one.by, known.spent), (3, 1, "adn more!".len()));
    }

    /// Puts one text after another into a field, with the caret behind what is new, and says what is noted.
    fn retyped(texts: &[&str], marked: Range<usize>) -> Vec<[String; 2]> {
        let mut one = field(texts[0], [mark(marked)]);
        let mut noted = Vec::new();
        for text in &texts[1..] {
            let [_, after] = same(&one.text, text);
            one.begins_to_fix(text);
            one.becomes(text);
            noted.extend(one.fixed(Some(text.len() - after), &Vocabulary::default()));
        }
        noted.extend(one.fixed(None, &Vocabulary::default()));
        noted
    }

    #[test]
    fn what_somebody_puts_right_themselves_is_noted() {
        let teh = [["teh".to_owned(), "the".to_owned()]];
        assert_eq!(retyped(&["see teh ", "see teh", "see te", "see t", "see th", "see the", "see the "], 4..7), teh);
        assert_eq!(retyped(&["see teh cat", "see the cat"], 4..7), teh, "all at once");
        assert_eq!(retyped(&["see teh", "see te", "see t", "see th", "see the"], 4..7), teh, "and then nothing");
        assert_eq!(retyped(&["teh cat", "a teh cat", "a the cat"], 0..3), teh, "it had moved");
        assert_eq!(retyped(&["teh cat", "te cat", "e cat", " cat", "t cat", "th cat", "the cat"], 0..3), teh);
    }

    #[test]
    fn what_isnt_a_slip_is_not_noted() {
        assert!(retyped(&["see teh", "see teh c", "see teh cat"], 4..7).is_empty(), "nobody changed it");
        assert!(retyped(&["wonderf", "wonderfu", "wonderful"], 0..7).is_empty(), "it only went on");
        assert!(retyped(&["see teh cat", "see cat"], 4..7).is_empty(), "it was taken out");
        assert!(retyped(&["see teh cat", "see my cat"], 4..7).is_empty(), "something else was meant");
        assert!(retyped(&["see teh cat", "see tehx cat"], 4..7).is_empty(), "that is no word either");
    }

    #[test]
    fn a_word_begins_where_it_begins() {
        let at = |text, at| word_at(text, at).to_owned();
        assert_eq!([at("a teh, b", 2), at("a teh", 1), at("a", 9), at("don't go", 0)], ["teh", "", "", "don't"]);
    }
}
