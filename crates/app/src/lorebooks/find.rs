//! What there is to find something in in a lorebook: every entry, whichever of them is open.

use rune::TextEdit;
use wackchatter_engine::{Leaf, Shelve, Tome};
use wackchatter_story::lore::{self, Book, Entry};

use super::entry::{Editor, GROUP, MEMO, SECONDARY, TEXT, key_of};
use super::{CHANCES, Lorebooks, MATCHING};
use crate::app::App;
use crate::find::{Part, Place, Text};

/// What an entry says. `editor` is there if it is the one that is open, and `fixed` is that nobody can change
/// it here.
fn say<'a>(entry: &'a Entry, editor: Option<&'a Editor>, fixed: bool, texts: &mut Vec<Text<'a>>) {
    let uid = entry.uid();
    let place = |part: Part| Place::Entry(uid, part);
    let key = |key: &str| editor.map(|_| key.to_owned());
    let writes = editor.filter(|_| !fixed);
    let memo = writes.map_or_else(|| entry.text("comment"), |editor| &editor.memo.text);
    texts.push(Text::new(place(Part::Name), key(MEMO), memo));
    let always = entry.flag("constant");
    if !always {
        let keys = entry.texts("key").into_iter().enumerate();
        texts.extend(keys.map(|(at, one)| Text::new(place(Part::Key(at)), key(&key_of(at, one)), one)));
    }
    let content = writes.map_or_else(|| entry.text("content"), |editor| &editor.text.text);
    texts.push(Text::new(place(Part::Words), key(TEXT), content));
    if fixed {
        return;
    }
    if !always && entry.flag("selective") {
        let place = place(Part::Secondary);
        texts.push(match writes {
            Some(editor) => Text::new(place, key(SECONDARY), &*editor.secondary.text),
            None => Text::new(place, None, lore::join(&entry.texts("keysecondary"))),
        });
    }
    let group = writes.map_or_else(|| entry.text("group"), |editor| &editor.group.text);
    texts.push(Text::new(place(Part::Group), key(GROUP), group));
}

impl Lorebooks {
    /// A field of the entry that is open, and what it is called.
    pub fn field(&mut self, part: Part) -> Option<(&mut TextEdit, String)> {
        let editor = self.editor.as_mut()?;
        let (edit, key) = match part {
            Part::Name => (&mut editor.memo, MEMO),
            Part::Words => (&mut editor.text, TEXT),
            Part::Secondary => (&mut editor.secondary, SECONDARY),
            Part::Group => (&mut editor.group, GROUP),
            Part::Key(_) => return None,
        };
        Some((edit, key.to_owned()))
    }

    fn editor_of(&self, uid: u64) -> Option<&Editor> {
        self.editor.as_ref().filter(|editor| editor.uid == uid)
    }
}

impl App {
    /// Everything in the book that is open in the tool. Without one it is only their names.
    pub fn say_book<'a>(&'a self, texts: &mut Vec<Text<'a>>) -> bool {
        let Some(open) = &self.view.books.open else { return false };
        for entry in open.entries.iter() {
            say(entry, self.lorebooks.editor_of(entry.uid()), open.tome == Tome::Card, texts);
        }
        true
    }

    /// The same for the card that is worked on in the Studio.
    pub fn say_card_book<'a>(&'a self, book: &'a Book, texts: &mut Vec<Text<'a>>) {
        for entry in book.entries() {
            let editor = self.lorebooks.editor_of(entry.uid()).filter(|_| self.is_on_card_book());
            say(entry, editor, false, texts);
        }
    }

    /// Opens an entry, and whatever is folded away about it that this part is in.
    pub fn show_entry(&mut self, uid: u64, part: Part) {
        self.show_card_book();
        let there = self.heard(self.lorebooks.sent) && self.lorebooks.editor_of(uid).is_some();
        if !there {
            let open = self.view.books.open.as_ref().map(|open| open.tome.clone());
            let book = if self.is_on_card_book() { Some(Tome::Studio) } else { open };
            self.shelve(Shelve::Look(Some(Leaf { book, entry: Some(uid) })));
        }
        let fold = match part {
            Part::Secondary => MATCHING,
            Part::Group => CHANCES,
            _ => return,
        };
        self.lorebooks.unfolded.insert(fold);
    }
}
