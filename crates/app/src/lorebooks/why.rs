//! What the last reply did with the entries of a book, and how that reads.

use std::collections::HashMap;

use wackchatter_engine::Tome;
use wackchatter_story::js;
use wackchatter_story::lore::{Entry, Lore, Owner, Reason, Which, Why};

/// What became of an entry that the last reply had something to do with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mark {
    Fired(Reason),
    Skipped(Why),
}

impl Mark {
    /// The key it was found by.
    pub fn key(&self) -> Option<&str> {
        match self {
            Self::Fired(Reason::Said { key, .. } | Reason::Entry { key }) => Some(key),
            _ => None,
        }
    }
}

fn is_from(tome: &Tome, entry: &Which) -> bool {
    tome.holds(entry.owner, &entry.book)
}

/// The marks of a book's entries, by their numbers. One that is only switched off has none: being
/// off says nothing about the last reply.
pub fn marks(lore: &Lore, tome: &Tome) -> HashMap<u64, Mark> {
    let skipped = lore.skipped.iter().filter(|one| one.why != Why::Off && is_from(tome, &one.entry));
    let skipped = skipped.map(|one| (one.entry.uid, Mark::Skipped(one.why)));
    // One that had to wait may have come in later.
    let fired = lore.fired.iter().filter(|one| is_from(tome, &one.entry));
    skipped.chain(fired.map(|one| (one.entry.uid, Mark::Fired(one.reason.clone())))).collect()
}

/// How many entries came from a book.
pub fn fired(lore: &Lore, tome: &Tome) -> usize {
    lore.fired.iter().filter(|one| is_from(tome, &one.entry)).count()
}

/// The book that most of them came from.
pub fn busiest(lore: &Lore) -> Option<Tome> {
    let mut best: Option<(usize, Tome)> = None;
    for one in &lore.fired {
        let tome =
            if one.entry.owner == Owner::Card { Tome::Card } else { Tome::Shelf(one.entry.book.as_str().into()) };
        let count = fired(lore, &tome);
        if best.as_ref().is_none_or(|(most, _)| count > *most) {
            best = Some((count, tome));
        }
    }
    best.map(|(_, tome)| tome)
}

/// Where a key was found, as a reader would say it.
fn found(back: usize, name: &str, yours: bool) -> String {
    let whose = if yours { "your".to_owned() } else { format!("{name}’s") };
    let what = if yours { "message" } else { "reply" };
    if back == 0 { format!("{whose} last {what}") } else { format!("{whose} {what} {back} back") }
}

/// The first of the groups it is in.
pub fn group(entry: &Entry) -> &str {
    js::trim(entry.text("group").split(',').next().unwrap_or_default())
}

/// What is known of the last reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Known {
    /// The chat doesn't draw on this book.
    Elsewhere,
    /// There was none since the app was started.
    Nothing,
    All,
}

/// Why an entry did or didn't go into the last reply, in a sentence. `reach` is how many messages are
/// looked through unless an entry says so itself.
pub fn line(mark: Option<&Mark>, entry: &Entry, reach: f64, known: Known) -> String {
    let Some(mark) = mark else {
        let keyless = entry.texts("key").into_iter().all(|key| js::trim(key).is_empty());
        if entry.flag("disable") {
            return "Switched off, so it is never sent.".into();
        }
        if keyless && !entry.flag("constant") {
            return "It has no keys, so it never fires.".into();
        }
        match known {
            Known::Elsewhere => return "This chat doesn’t draw on this book.".into(),
            Known::Nothing => return "Nothing was asked for in this chat since the app was started.".into(),
            Known::All => {}
        }
        if entry.flag("constant") {
            return "Always on, but it did not go into the last reply.".into();
        }
        let reach = entry.get("scanDepth").and_then(serde_json::Value::as_f64).unwrap_or(reach);
        let last = if reach == 1.0 { "message".into() } else { format!("{} messages", js::number_to_string(reach)) };
        return format!("Did not fire: none of its keys were in the last {last}.");
    };
    match mark {
        Mark::Fired(Reason::Always) => "Fired: it is always on.".into(),
        Mark::Fired(Reason::Entry { key }) => format!("Fired: another entry’s text held ‘{key}’."),
        Mark::Fired(Reason::Said { key, by: None }) => format!("Fired: matched ‘{key}’."),
        Mark::Fired(Reason::Said { key, by: Some((back, name, yours)) }) => {
            format!("Fired: matched ‘{key}’ in {}.", found(*back, name, *yours))
        }
        Mark::Skipped(Why::Chance) => {
            let chance = js::number_to_string(entry.number("probability"));
            format!("Skipped: a key matched, but it lost its {chance}% chance roll this turn.")
        }
        Mark::Skipped(Why::Group) => {
            let group = Some(group(entry)).filter(|group| !group.is_empty());
            let group = group.map_or_else(String::new, |group| format!(", ‘{group}’"));
            format!("Skipped: another entry won its group{group}.")
        }
        Mark::Skipped(Why::NoRoom(tokens)) => {
            format!("Skipped: the lore budget was spent (it needed {tokens} tokens).")
        }
        Mark::Skipped(Why::Waiting) => "Skipped: it waits until other entries have fired.".into(),
        Mark::Skipped(Why::Empty) => "Skipped: it has no text.".into(),
        Mark::Skipped(Why::Vectorized) => "Skipped: it is marked for vector search, which this app does not do.".into(),
        Mark::Skipped(Why::Off) => "Skipped.".into(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use wackchatter_story::lore::{Book, Fired, Placement, Skipped};

    use super::*;

    fn which(owner: Owner, book: &str, uid: u64) -> Which {
        Which { owner, book: book.into(), uid, label: format!("Entry {uid}") }
    }

    fn came(owner: Owner, book: &str, uid: u64) -> Fired {
        let reason = Reason::Said { key: "tavern".into(), by: Some((0, "Wren".into(), true)) };
        let entry = which(owner, book, uid);
        let (text, placement) = (String::new(), Placement::Before);
        Fired { entry, text, tokens: 3, weight: 100.0, placement, moved_from: None, reason, round: 0 }
    }

    fn entry(more: serde_json::Value) -> Entry {
        let mut entry = json!({ "uid": 1, "key": ["tavern"], "content": "x" });
        entry.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        Book::read(&json!({ "entries": { "1": entry } }), "x").entry(1).unwrap().clone()
    }

    /// The same as `src/shell/lore.test.ts` of 3.3 says.
    #[test]
    fn a_book_has_the_marks_of_its_own_entries() {
        let harbour = Tome::Shelf("Harbour".into());
        let lore = Lore {
            fired: vec![
                came(Owner::Linked, "Harbour", 1),
                came(Owner::Card, "Harbour", 2),
                came(Owner::Linked, "Harbour", 4),
            ],
            skipped: vec![
                Skipped { entry: which(Owner::Linked, "Harbour", 3), why: Why::Chance },
                Skipped { entry: which(Owner::Linked, "Harbour", 4), why: Why::Waiting },
                Skipped { entry: which(Owner::Linked, "Harbour", 5), why: Why::Off },
            ],
            ..Lore::default()
        };
        let all = marks(&lore, &harbour);
        let mut numbers: Vec<u64> = all.keys().copied().collect();
        numbers.sort_unstable();
        assert_eq!(numbers, [1, 3, 4], "one that is only off has no mark");
        assert_eq!(all[&3], Mark::Skipped(Why::Chance));
        assert!(matches!(all[&4], Mark::Fired(_)), "it had to wait, and then came in");
        assert_eq!(marks(&lore, &Tome::Card).keys().copied().collect::<Vec<_>>(), [2]);
        assert_eq!((fired(&lore, &harbour), busiest(&lore)), (2, Some(harbour)));
        assert_eq!(busiest(&Lore::default()), None);
    }

    #[test]
    fn why_an_entry_came_in_or_stayed_out() {
        let said = |by| Some(Mark::Fired(Reason::Said { key: "tavern".into(), by }));
        let says = |mark: Option<Mark>, more| line(mark.as_ref(), &entry(more), 2.0, Known::All);
        assert_eq!(
            says(said(Some((0, "Wren".into(), true))), json!({})),
            "Fired: matched ‘tavern’ in your last message."
        );
        let back = said(Some((1, "Mika".into(), false)));
        assert_eq!(says(back, json!({})), "Fired: matched ‘tavern’ in Mika’s reply 1 back.");
        assert_eq!(says(said(None), json!({})), "Fired: matched ‘tavern’.");
        let lost = says(Some(Mark::Skipped(Why::Chance)), json!({ "probability": 40 }));
        assert_eq!(lost, "Skipped: a key matched, but it lost its 40% chance roll this turn.");
        let group = says(Some(Mark::Skipped(Why::Group)), json!({ "group": "weather, mood" }));
        assert_eq!(group, "Skipped: another entry won its group, ‘weather’.");
        assert_eq!(says(None, json!({})), "Did not fire: none of its keys were in the last 2 messages.");
        assert_eq!(says(None, json!({ "scanDepth": 1 })), "Did not fire: none of its keys were in the last message.");
        assert_eq!(says(None, json!({ "disable": true })), "Switched off, so it is never sent.");
        assert_eq!(says(None, json!({ "key": [" "] })), "It has no keys, so it never fires.");
        assert_eq!(line(None, &entry(json!({})), 2.0, Known::Elsewhere), "This chat doesn’t draw on this book.");
    }
}
