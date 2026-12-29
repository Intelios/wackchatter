//! What is another on a card than in the library, one thing at a time, and putting that back.

use std::collections::HashMap;

use super::{LINES, LISTS, TEXTS, Work};
use crate::lore::Entry;

/// Something that can be put back alone.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// Its name, and with that its file's.
    Name,
    /// The folder it is in, which is nothing of the card's own.
    Folder,
    /// Its picture, which isn't either.
    Portrait,
    /// One of its texts, by its key.
    Text(&'static str),
    /// One of its lists of words.
    List(&'static str),
    /// All of the alternate ones.
    Greetings,
    Updates,
    Link,
    /// An entry of its lorebook, by its number.
    Entry(u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Since {
    pub part: Part,
    pub label: String,
    pub how: How,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    /// Other words than before.
    Words(Diff),
    From {
        before: String,
        after: String,
    },
    /// What happened, in a word or two.
    Plain(&'static str),
}

/// Where two texts differ: what was taken out and what was put in, with a little to either side.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    pub lead: String,
    pub gone: String,
    pub added: String,
    pub tail: String,
}

impl Diff {
    pub fn of(before: &str, after: &str) -> Self {
        const LEAD: usize = 16;
        const TAIL: usize = 12;
        const MOST: usize = 60;
        let (was, is): (Vec<char>, Vec<char>) = (before.chars().collect(), after.chars().collect());
        let start = was.iter().zip(&is).take_while(|(a, b)| a == b).count();
        let end = was[start..].iter().rev().zip(is[start..].iter().rev()).take_while(|(a, b)| a == b).count();
        let flat = |letters: &[char]| {
            let mut line = String::new();
            for letter in letters {
                if !letter.is_whitespace() {
                    line.push(*letter);
                } else if !line.ends_with(' ') {
                    line.push(' ');
                }
            }
            line
        };
        let clipped = |letters: &[char]| {
            let line = flat(letters);
            match line.char_indices().nth(MOST) {
                Some((at, _)) => format!("{}…", &line[..at]),
                None => line,
            }
        };
        let (lead, rest) = (flat(&was[start.saturating_sub(LEAD)..start]), &is[is.len() - end..]);
        let tail = flat(&rest[..rest.len().min(TAIL)]);
        Self {
            lead: if start > LEAD { format!("…{lead}") } else { lead },
            gone: clipped(&was[start..was.len() - end]),
            added: clipped(&is[start..is.len() - end]),
            tail: if rest.len() > TAIL { format!("{tail}…") } else { tail },
        }
    }
}

/// How a list is another, for one that is.
fn listed<T: PartialEq + Ord>(before: &[T], after: &[T], noun: &str) -> Option<How> {
    if before == after {
        return None;
    }
    if before.len() != after.len() {
        let count = |list: &[T]| format!("{} {noun}", list.len());
        return Some(How::From { before: count(before), after: count(after) });
    }
    let (mut was, mut is): (Vec<&T>, Vec<&T>) = (before.iter().collect(), after.iter().collect());
    was.sort_unstable();
    is.sort_unstable();
    Some(How::Plain(if was == is { "Reordered" } else { "Edited" }))
}

/// Whether two entries say and do the same. Where they stand in the list is no part of that.
fn same(a: &Entry, b: &Entry) -> bool {
    let mut at = a.clone();
    at.set("displayIndex", b.get("displayIndex").cloned().unwrap_or_default());
    at == *b
}

impl Work {
    /// Everything that is another than in `before`, which is in the first of these folders and goes into
    /// the other one.
    pub fn since(&self, before: &Self, folders: [&str; 2]) -> Vec<Since> {
        let mut all = Vec::new();
        let mut add = |part, label: &str, how| all.push(Since { part, label: label.to_owned(), how });
        if self.name() != before.name() {
            let (was, after) = (before.name().to_owned(), self.name().to_owned());
            add(Part::Name, "Name", How::From { before: was, after });
        }
        if folders[0] != folders[1] {
            let [before, after] = folders.map(|folder| if folder.is_empty() { "Top level" } else { folder }.to_owned());
            add(Part::Folder, "Folder", How::From { before, after });
        }
        let texts = TEXTS.map(|(key, _, label)| (key, label)).into_iter().chain(LINES);
        for (key, label) in texts.filter(|(key, _)| self.text(key) != before.text(key)) {
            add(Part::Text(key), label, How::Words(Diff::of(before.text(key), self.text(key))));
        }
        let greetings = |work: &Self| work.greetings.iter().map(|(_, text)| text.clone()).collect::<Vec<_>>();
        if let Some(how) = listed(&greetings(before), &greetings(self), "greetings") {
            add(Part::Greetings, "Alternate greetings", how);
        }
        for (key, label, noun) in LISTS {
            if let Some(how) = listed(&before.list(key), &self.list(key), noun) {
                add(Part::List(key), label, how);
            }
        }
        // Whatever they are worth to somebody who reads them on the page, empty ones included.
        let updates = |work: &Self| -> Vec<(String, String)> {
            work.updates.iter().map(|(_, update)| (update.label.clone(), update.text.clone())).collect()
        };
        if let Some(how) = listed(&updates(before), &updates(self), "updates") {
            add(Part::Updates, "Updates", how);
        }
        if self.link() != before.link() {
            let [was, after] = [before.link(), self.link()].map(|link| link.unwrap_or("None").to_owned());
            add(Part::Link, "Linked lorebook", How::From { before: was, after });
        }
        let was: HashMap<u64, _> = before.book.entries().into_iter().map(|entry| (entry.uid(), entry)).collect();
        for entry in self.book.entries() {
            let how = match was.get(&entry.uid()) {
                None => How::Plain("New entry"),
                Some(old) if same(old, entry) => continue,
                Some(old) if old.text("content") == entry.text("content") => How::Plain("Settings changed"),
                Some(old) => How::Words(Diff::of(old.text("content"), entry.text("content"))),
            };
            let label = was.get(&entry.uid()).map_or_else(|| entry.label(), |old| old.label());
            add(Part::Entry(entry.uid()), &format!("Lore: {label}"), how);
        }
        for gone in before.book.entries().into_iter().filter(|entry| self.book.entry(entry.uid()).is_none()) {
            add(Part::Entry(gone.uid()), &format!("Lore: {}", gone.label()), How::Plain("Deleted"));
        }
        all
    }

    /// Has one thing be as it was. The folder and the picture are somebody else's to see to.
    pub(super) fn put_back(&mut self, part: &Part, before: &Self) {
        match part {
            Part::Name => self.rename(before.name()),
            Part::Folder | Part::Portrait => {}
            Part::Text(key) => self.put(key, before.text(key).into()),
            Part::List(key) => self.put(key, before.list(key).into()),
            Part::Greetings => self.greetings.clone_from(&before.greetings),
            Part::Updates => self.updates.clone_from(&before.updates),
            Part::Link => self.card = self.card.linked_to(before.link()),
            Part::Entry(uid) => self.book.restore(*uid, &before.book),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::{Card, Edit, Update};
    use super::*;

    fn opened() -> Work {
        let entry = |id: u64, content: &str| json!({ "id": id, "keys": ["k"], "content": content, "comment": content });
        let card = json!({ "spec": "chara_card_v2", "data": {
            "name": "Wren", "description": "She keeps the lamp at the point, alone.", "alternate_greetings": ["One.", "Two."],
            "tags": ["sea", "slow"], "character_book": { "entries": [entry(0, "lamp"), entry(1, "gate"), entry(2, "boat")] },
        }});
        Work::new(Card::read(card).unwrap())
    }

    #[test]
    fn it_says_where_two_texts_differ() {
        let diff = |before, after| {
            let Diff { lead, gone, added, tail } = Diff::of(before, after);
            [lead, gone, added, tail].join("|")
        };
        assert_eq!(diff("the lamp", "the old lamp"), "the ||old |lamp");
        assert_eq!(
            diff("She keeps the lamp at the point, alone.", "She keeps the lamp at the point, with a dog."),
            "…p at the point, |alone|with a dog|."
        );
        assert_eq!(diff("", "One\n\ntwo é"), "||One two é|");
        let long = "x".repeat(80);
        assert_eq!(diff("", &long), format!("||{}…|", "x".repeat(60)));
    }

    #[test]
    fn everything_that_changed_is_named_and_goes_back_alone() {
        let opened = opened();
        let mut work = opened.clone();
        assert!(work.since(&opened, ["", ""]).is_empty());
        work.rename("Wrenna");
        let ids: Vec<u32> = work.greetings().iter().map(|(id, _)| *id).collect();
        for edit in [
            Edit::Text("description", "She keeps the lamp at the point, with a dog.".into()),
            Edit::OrderGreetings(vec![ids[1], ids[0]]),
            Edit::List("tags", vec!["sea".into()]),
            Edit::AddUpdate(Update { label: "Now".into(), text: String::new() }),
            Edit::Link(Some("Coast".into())),
        ] {
            work.edit(edit, &opened);
        }
        work.book_mut().entry_mut(0).unwrap().set("constant", json!(true));
        work.book_mut().remove(1);
        let new = work.book_mut().add();
        work.book_mut().arrange(&[2, 0, new]);

        let since = work.since(&opened, ["", "Drafts"]);
        let from = |before: &str, after: &str| How::From { before: before.into(), after: after.into() };
        let said: Vec<(&str, How)> = since.iter().map(|one| (&*one.label, one.how.clone())).collect();
        let entry = format!("Lore: {}", work.book().entry(new).unwrap().label());
        assert_eq!(
            said,
            [
                ("Name", from("Wren", "Wrenna")),
                ("Folder", from("Top level", "Drafts")),
                (
                    "Description",
                    How::Words(Diff {
                        lead: "…p at the point, ".into(),
                        gone: "alone".into(),
                        added: "with a dog".into(),
                        tail: ".".into()
                    })
                ),
                ("Alternate greetings", How::Plain("Reordered")),
                ("Tags", from("2 tags", "1 tags")),
                ("Updates", from("0 updates", "1 updates")),
                ("Linked lorebook", from("None", "Coast")),
                ("Lore: lamp", How::Plain("Settings changed")),
                (&entry, How::Plain("New entry")),
                ("Lore: gate", How::Plain("Deleted")),
            ],
            "where an entry stands in the list is no change to it"
        );
        for one in since {
            work.edit(Edit::PutBack(one.part), &opened);
        }
        assert!(work.since(&opened, ["", ""]).is_empty());
        let says: Vec<&str> = work.book().entries().into_iter().map(|entry| entry.text("content")).collect();
        assert_eq!(says.len(), 3, "the one that was deleted is back: {says:?}");
    }
}
