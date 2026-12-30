//! What is right in one library and in no dictionary: the names and made-up words of its worlds.
//!
//! Models hardly ever misspell, so a word that one used in two messages is right. So is whatever somebody or something
//! is called: characters, personas, and what sets off an entry of a lorebook. Reading all of it also tells the speller
//! where it would have marked a word that is right, and it is slower to do so from then on.
//!
//! All of this is counted anew whenever a library is opened, and none of it is written down anywhere.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use wackchatter_library::{Library, Spelling};
use wackchatter_story::card::Card;
use wackchatter_story::lore::Book;
use wackspell::split::{What, pieces};
use wackspell::{Heard, Own, Speller};

/// What the speller knows of a library and whoever writes in it.
#[derive(Clone, Debug, Default)]
pub struct Vocabulary {
    /// No other one has this number, and none has 0.
    pub number: u64,
    pub own: Own,
    /// The words somebody added, in that order.
    pub words: Vec<Arc<str>>,
    /// How many things were learned from what they fixed and what they left.
    pub learned: usize,
    /// How many slips it knows that were made up.
    pub made_up: usize,
}

/// The number the next one gets.
static NUMBER: AtomicU64 = AtomicU64::new(1);

/// In so many messages a word has to be to be right.
const VOTES: u32 = 2;
/// A word on a card counts for one, and for another one when it is there so often.
const OFTEN: u32 = 3;
/// A model may have copied a slip. It is one if hardly any message has it and another word is so much commoner.
const COPIED: u32 = 4;
const COMMONER: u32 = 30;
/// What a slip counts that was made up, when one that was made counts for one.
const MADE_UP: f32 = 0.5;

/// A word that isn't an everyday one.
#[derive(Debug, Default)]
struct Word {
    /// How many messages it was in, and how often in all.
    votes: u32,
    times: u32,
    /// The ways it was written, and how often each.
    written: Vec<(Box<str>, u32)>,
    lacks_apostrophe: bool,
}

impl Word {
    /// Models leave an apostrophe out on purpose when somebody in a story texts. Everywhere else that is a slip.
    fn is_right(&self) -> bool {
        self.votes >= VOTES && !self.lacks_apostrophe
    }

    fn written(&self) -> &str {
        self.written.iter().max_by_key(|(_, times)| *times).map_or("", |(word, _)| word)
    }
}

/// Everything that was read so far.
#[derive(Debug, Default)]
pub struct Read {
    /// Words by how they are when they are small. What everybody knows is only counted.
    strange: HashMap<Box<str>, Word>,
    common: HashMap<Box<str>, u32>,
    all: u32,
    /// What models wrote, and what somebody wrote.
    right: Heard,
    yours: Heard,
    /// The words of theirs that aren't everyday ones.
    typed: HashSet<Box<str>>,
    names: HashSet<Arc<str>>,
}

fn plain(word: &str) -> Box<str> {
    word.to_lowercase().replace('’', "'").into()
}

impl Read {
    /// Reads all there is in a library. It gives up when it is told to, and does without what can't be read.
    pub fn library(&mut self, library: &Library, stop: &AtomicBool) {
        let stops = || stop.load(Ordering::SeqCst);
        if stops() {
            return;
        }
        for file in library.character_files().unwrap_or_default() {
            if stops() {
                return;
            }
            if let Ok(character) = file.read() {
                self.card(&character.card);
            }
        }
        for id in library.lorebooks().unwrap_or_default() {
            if stops() {
                return;
            }
            if let Ok(Some((book, _))) = library.lorebook(&id) {
                self.book(&book);
            }
        }
        // Chat by chat, so that nobody waits for the file who has something to write into it.
        let Ok(chats) = library.chats() else { return };
        for id in chats.ids().unwrap_or_default() {
            if stops() {
                return;
            }
            for (yours, text) in chats.said(&id).unwrap_or_default() {
                self.said(&text, yours);
            }
        }
    }

    /// A message. Says whether there is another word that is right now.
    pub fn said(&mut self, text: &str, yours: bool) -> bool {
        let speller = Speller::english();
        if yours {
            speller.hear(text, &mut self.yours);
            let words = pieces(text).into_iter().filter(|piece| piece.what == What::Word).map(|piece| &text[piece.at]);
            self.typed.extend(words.filter(|word| !speller.is_word(word)).map(plain));
            return false;
        }
        speller.hear(text, &mut self.right);
        self.votes(text)
    }

    /// Counts the words of a text, which has one vote for each of them.
    fn votes(&mut self, text: &str) -> bool {
        let mut here: HashMap<&str, u32> = HashMap::new();
        for piece in pieces(text).into_iter().filter(|piece| piece.what == What::Word) {
            *here.entry(&text[piece.at]).or_default() += 1;
        }
        let mut voted = HashSet::new();
        let mut new = false;
        for (word, times) in here {
            self.all = self.all.saturating_add(times);
            let small = plain(word);
            if Speller::english().is_word(word) {
                *self.common.entry(small).or_default() += times;
                continue;
            }
            let first = voted.insert(small.clone());
            let known = self.strange.entry(small).or_insert_with_key(|small| Word {
                lacks_apostrophe: Speller::english().lacks_apostrophe(small),
                ..Word::default()
            });
            let before = known.is_right();
            known.times += times;
            known.votes += u32::from(first);
            match known.written.iter_mut().find(|(one, _)| **one == *word) {
                Some((_, all)) => *all += times,
                None => known.written.push((word.into(), times)),
            }
            new |= !before && known.is_right();
        }
        new
    }

    /// What is on a card. Whoever wrote it may have slipped, so that is one vote, and two for what they went on with.
    fn card(&mut self, card: &Card) {
        self.name(card.name());
        self.name(card.text("nickname"));
        let texts = ["description", "personality", "scenario", "mes_example"].map(|field| card.text(field));
        let texts: Vec<&str> = texts.into_iter().chain(card.greetings()).collect();
        self.one(&texts.join("\n"));
        if let Some(book) = card.data().get("character_book").and_then(serde_json::Value::as_object) {
            self.book(&Book::from_card(book));
        }
    }

    fn book(&mut self, book: &Book) {
        let mut content = String::new();
        for entry in book.entries() {
            // Some are patterns, and no words.
            let keys = ["key", "keysecondary"].into_iter().flat_map(|field| entry.texts(field));
            keys.filter(|key| !key.starts_with('/')).for_each(|key| self.name(key));
            content.push_str(entry.text("content"));
            content.push('\n');
        }
        self.one(&content);
    }

    /// Something that somebody wrote in one go.
    fn one(&mut self, text: &str) {
        self.votes(text);
        let mut times: HashMap<Box<str>, u32> = HashMap::new();
        for piece in pieces(text).into_iter().filter(|piece| piece.what == What::Word) {
            *times.entry(plain(&text[piece.at])).or_default() += 1;
        }
        for (word, _) in times.into_iter().filter(|(_, times)| *times >= OFTEN) {
            if let Some(known) = self.strange.get_mut(&word) {
                known.votes += 1;
            }
        }
    }

    /// What somebody or something is called.
    fn name(&mut self, name: &str) {
        for piece in pieces(name).into_iter().filter(|piece| piece.what == What::Word) {
            self.names.insert(name[piece.at].into());
        }
    }

    /// Everybody there is. Says whether anybody is new.
    pub fn names<'n>(&mut self, all: impl IntoIterator<Item = &'n str>) -> bool {
        let before = self.names.len();
        all.into_iter().for_each(|name| self.name(name));
        self.names.len() > before
    }

    /// Whether a word that models used now and then is only somebody's slip that they copied.
    fn is_copied(&self, small: &str, word: &Word) -> bool {
        if word.votes > COPIED || !self.typed.contains(small) || word.written().contains(char::is_uppercase) {
            return false;
        }
        let speller = Speller::english();
        speller.guess(small, &Own::default()).first().is_some_and(|meant| {
            let times = self.common.get(&plain(meant)).copied().unwrap_or_default();
            times >= COMMONER * word.times && speller.is_slip(small, meant)
        })
    }

    /// All that is known from that.
    pub fn own(&self) -> Own {
        let strange = self.strange.iter().filter(|(small, word)| word.is_right() && !self.is_copied(small, word));
        Own::default()
            .words(strange.map(|(_, word)| (word.written(), word.times)), self.all)
            .words(self.names.iter().map(|name| (&**name, 1)), 1000)
            .heard(&self.right, &self.yours)
    }
}

impl Vocabulary {
    /// All that a library says is right, for whoever has the time to wait for it.
    pub fn read(library: &Library) -> Own {
        let mut read = Read::default();
        read.library(library, &AtomicBool::new(false));
        read.names(library.personas().unwrap_or_default().iter().map(|persona| persona.name.as_str()));
        read.own()
    }

    /// What was read, and what somebody told the speller themselves.
    pub fn new(read: Own, spelling: &Spelling) -> Self {
        let own = read
            .words(spelling.words().map(|word| (word, 1)), 1000)
            .fixes(spelling.fixes().map(|fix| (fix.typed, fix.meant, fix.times as f32)))
            .fixes(spelling.made_up().map(|fix| (fix.typed, fix.meant, MADE_UP)))
            .left(spelling.left());
        Self {
            number: NUMBER.fetch_add(1, Ordering::Relaxed),
            own,
            words: spelling.words().map(Into::into).collect(),
            learned: spelling.fixes().count() + spelling.left().count(),
            made_up: spelling.made_up().count(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrong(text: &str, read: &Read, spelling: &Spelling) -> Vec<String> {
        let marks = Speller::english().check(text, &Vocabulary::new(read.own(), spelling).own);
        marks.into_iter().map(|mark| text[mark.at].to_owned()).collect()
    }

    fn nothing() -> Spelling {
        Spelling::default()
    }

    #[test]
    fn a_word_is_right_once_two_replies_have_it() {
        let mut read = Read::default();
        let text = "The wyrmling sleeps beside another wyrmling.";
        assert!(!read.said(text, false));
        assert_eq!(wrong("a wyrmling", &read, &nothing()), ["wyrmling"], "one message is one vote");
        assert!(read.said("You feed the Wyrmling.", false));
        assert!(wrong("a wyrmling", &read, &nothing()).is_empty());
        assert!(!read.said("And the wyrmling again.", false), "that is nothing new");
        assert!(!read.said("my vyrmling, my vyrmling", true) && !read.said("vyrmling", true));
        assert_eq!(wrong("a vyrmling", &read, &nothing()), ["vyrmling"], "what you write yourself has no vote");
    }

    #[test]
    fn a_slip_that_a_model_copied_is_still_one() {
        let mut read = Read::default();
        for _ in 0..40 {
            read.said("She will definitely wait, definitely, and he definitely won’t.", false);
        }
        read.said("i definately will", true);
        for _ in 0..2 {
            read.said("You said you definately will.", false);
        }
        assert_eq!(wrong("definately", &read, &nothing()), ["definately"]);
        for _ in 0..3 {
            read.said("It is definately so.", false);
        }
        assert!(wrong("definately", &read, &nothing()).is_empty(), "by now it seems to be meant");
    }

    #[test]
    fn a_slip_that_was_made_up_is_only_likely() {
        let mut spelling = nothing();
        spelling.make_up([["desrt", "dessert"]]);
        let first = |text: &str, spelling: &Spelling| {
            let at = text.find("desrt").unwrap();
            let own = Vocabulary::new(Own::default(), spelling).own;
            Speller::english().suggest(text, &(at..at + 5), &own)[0].clone()
        };
        let on_foot = "They crossed the desrt on foot";
        assert_eq!([first("desrt", &spelling), first(on_foot, &spelling)], ["dessert", "desert"]);
        spelling.note("desrt", "dessert");
        assert_eq!(first(on_foot, &spelling), "dessert", "one that was made is sure");
        let known = Vocabulary::new(Own::default(), &spelling);
        assert_eq!((known.learned, known.made_up), (1, 1));
    }

    #[test]
    fn nobody_learns_from_text_messages_to_leave_apostrophes_out() {
        let mut read = Read::default();
        for _ in 0..40 {
            read.said("*His phone buzzes.* im late, dont wait. thats all, xoxo", false);
        }
        assert_eq!(wrong("im sure thats xoxo", &read, &nothing()), ["im", "thats"]);
    }

    #[test]
    fn everything_with_a_name_is_right() {
        let mut read = Read::default();
        assert_eq!(wrong("then kaelthar smiles", &read, &nothing()), ["kaelthar"]);
        assert!(read.names(["Kaelthar Vexholm", "Mira"]) && !read.names(["Mira"]));
        assert_eq!(wrong("then kaelthar of vexholm smiles", &read, &nothing()), [""; 0]);
        assert_eq!(Speller::english().guess("kaeltar", &read.own())[0], "Kaelthar");
        let book = serde_json::json!({ "entries": {
            "0": { "uid": 0, "key": ["aetherbloom", "/zzyzx\\d+/"], "keysecondary": ["duskfen"], "content": "It glimmers." },
        }});
        read.book(&Book::read(&book, "Plants"));
        assert!(wrong("an aetherbloom from the duskfen", &read, &nothing()).is_empty());
        assert_eq!(wrong("some zzyzx", &read, &nothing()), ["zzyzx"]);
    }

    #[test]
    fn what_a_card_goes_on_about_is_right() {
        let card = |description: &str| {
            Card::read(
                serde_json::json!({ "spec": "chara_card_v2", "data": { "name": "Ysolde", "description": description }}),
            )
            .unwrap()
        };
        let mut read = Read::default();
        read.card(&card(
            "She hunts a gloomwisp. The gloomwisp fears her, as every gloomwisp does. She has a frostlanse.",
        ));
        assert!(wrong("a gloomwisp", &read, &nothing()).is_empty());
        assert_eq!(wrong("a frostlanse", &read, &nothing()), ["frostlanse"], "that may be a slip");
    }

    #[test]
    fn what_somebody_says_themselves_counts_most() {
        let read = Read::default();
        let mut spelling = Spelling::default();
        spelling.add("smol");
        spelling.leave(["lost", "there", "way"]);
        spelling.note("qblr", "umbrella");
        assert!(wrong("a smol cat lost there way", &read, &spelling).is_empty());
        let vocabulary = Vocabulary::new(read.own(), &spelling);
        assert_eq!((vocabulary.words, vocabulary.learned), (vec!["smol".into()], 2));
        assert_eq!(Speller::english().guess("qblr", &vocabulary.own)[0], "umbrella");
    }
}
