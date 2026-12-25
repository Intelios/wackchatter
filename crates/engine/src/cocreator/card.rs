//! What a Co-Creator can do to a character card.

use serde_json::{Value, json};
use wackchatter_story::draft::lore::place as part_of;
use wackchatter_story::draft::{Change, Draft};
use wackchatter_story::lore::{join, split};
use wackcore::ToolDef;

use super::tools::{
    Among, Args, Bench, Done, Outcome, Text, beginning, edited, left_out, listed, meant, news as text_news, plain, tool,
};

/// A card's fields by the names the model uses, where each is in a draft, and what models that
/// know other formats call them.
const FIELDS: [(&str, &str, &[&str]); 12] = [
    ("name", "name", &[]),
    ("description", "description", &[]),
    ("personality", "personality", &[]),
    ("scenario", "scenario", &[]),
    ("first_message", "first_mes", &["first_mes", "first_msg", "greeting", "opening", "opening_message"]),
    (GREETING, "greetings", &["alternate_greetings", "alt_greeting", "alt_greetings"]),
    ("example_dialogue", "mes_example", &["mes_example", "example_dialog", "message_example", "examples"]),
    ("tags", TAGS, &["tag"]),
    ("creator_notes", "creator_notes", &["creator_note", "notes"]),
    ("system_prompt", "system_prompt", &[]),
    ("post_history_instructions", "post_history_instructions", &["post_history", "jailbreak"]),
    (ENTRY, "entries", &["entry", "lorebook", "lorebook_entries", "character_book", "world_info"]),
];

const GREETING: &str = "alternate_greeting";
/// An entry of the card's own lorebook. They go by their names.
const ENTRY: &str = "lorebook_entry";
const TAGS: &str = "tags";

pub(super) fn tools() -> Vec<ToolDef> {
    let names: Vec<&str> = FIELDS.iter().map(|(name, ..)| *name).collect();
    let field = json!({ "type": "string", "enum": names });
    // An entry is more than a text, so it has a tool of its own to be written with.
    let written: Vec<&str> = names.iter().copied().filter(|name| *name != ENTRY).collect();
    let number = json!({ "type": "integer", "description": "Which alternate greeting, from 1. Leave it out for any other field." });
    let entry = json!({ "type": "string", "description": "Which lorebook entry, by its name. Leave it out for any other field." });
    let greeting = json!({ "type": "integer", "description": "Which alternate greeting, from 1." });
    vec![
        tool(
            "read_field",
            "Read a field of the card as it is now, or the whole card when no field is given. You only need it when you have lost track of what a field says.",
            json!({ "field": field, "number": number, "entry": entry }),
            &[],
        ),
        tool(
            "edit_field",
            "Change part of a field: old_text makes way for new_text, and the rest stays as it is.",
            json!({
                "field": { "type": "string", "enum": names, "description": "Which field. It can be left out when only one of them says old_text." },
                "number": number,
                "entry": entry,
                "old_text": { "type": "string", "description": "The words to replace, copied from the field. Just enough of them to find the place." },
                "new_text": { "type": "string", "description": "What to put there instead. Empty takes the words out." },
                "everywhere": { "type": "boolean", "description": "Change every place that says old_text, such as a name: in the field, or in the whole card when no field is given. Otherwise there must be only one." },
            }),
            &["old_text", "new_text"],
        ),
        tool(
            "write_field",
            "Write a whole field, in place of anything that is in it. For alternate_greeting, leave out the number to add a new one.",
            json!({ "field": { "type": "string", "enum": written }, "number": number, "text": { "type": "string", "description": "All of what the field should say." } }),
            &["field", "text"],
        ),
        tool("remove_greeting", "Take out an alternate greeting.", json!({ "number": greeting }), &["number"]),
        tool(
            "move_greeting",
            "Put an alternate greeting somewhere else among the others.",
            json!({ "number": greeting, "to": { "type": "integer", "description": "The number it should have." } }),
            &["number", "to"],
        ),
        tool(
            "write_entry",
            "Write an entry of the card's own lorebook. It is a new one when none has this name. Of one that is there, only what you give changes.",
            json!({
                "entry": { "type": "string", "description": "Its name, such as the place or the person it is about." },
                "keys": { "type": "array", "items": { "type": "string" }, "description": "The words that bring it in when they come up in the chat." },
                "text": { "type": "string", "description": "All of what it should say." },
                "always": { "type": "boolean", "description": "It goes in every time, whatever is said." },
                "on": { "type": "boolean", "description": "Whether it can go in at all." },
                "new_name": { "type": "string", "description": "Another name for one that is there." },
            }),
            &["entry"],
        ),
        tool(
            "remove_entry",
            "Take an entry out of the card's lorebook.",
            json!({ "entry": { "type": "string", "description": "Its name." } }),
            &["entry"],
        ),
    ]
}

fn text(draft: &Draft, what: &str, place: &str) -> Text {
    let says = match place {
        TAGS => tags_shown(&draft.list(TAGS)),
        place if is_keys(place) => join(&draft.list(place)),
        _ => draft.text(place).to_owned(),
    };
    Text { what: what.into(), place: place.into(), says }
}

fn is_keys(place: &str) -> bool {
    place.starts_with("entry/") && place.ends_with("/keys")
}

/// Every text of the card, in the order they are shown. A name that is changed everywhere is changed
/// in the names and keys of the lorebook's entries too, which nobody means otherwise.
fn texts(draft: &Draft, everywhere: bool) -> Vec<Text> {
    let each = FIELDS.iter().flat_map(|(name, place, _)| match *name {
        GREETING => {
            let greetings = draft.list("greetings").into_iter().enumerate();
            greetings.map(|(index, id)| text(draft, &called(index + 1), &format!("greeting/{id}"))).collect()
        }
        ENTRY => {
            let parts: &[&str] = if everywhere { &["name", "keys", "text"] } else { &["text"] };
            let each = |id| {
                let what = entry_called(draft, id);
                parts.iter().map(move |part| text(draft, &what, &part_of(id, part)))
            };
            draft.list("entries").into_iter().flat_map(each).collect()
        }
        _ => vec![text(draft, name, place)],
    });
    each.collect()
}

/// The text a model means, if it said.
fn named(draft: &Draft, args: &Args) -> Result<Option<Text>, String> {
    // Only greetings have numbers, and only the lorebook has entries.
    let field = match args.get("field") {
        None if args.text("entry").is_some() => (ENTRY, "entries"),
        None if args.number("number").is_none() => return Ok(None),
        None => (GREETING, "greetings"),
        Some(_) => field(args)?,
    };
    if field.0 == ENTRY {
        let ids = draft.list("entries");
        let id = match (args.text("entry"), &ids[..]) {
            (None, [only]) => only,
            (asked, _) => entry(draft, asked)?,
        };
        return Ok(Some(text(draft, &entry_called(draft, id), &part_of(id, "text"))));
    }
    if field.0 != GREETING {
        return Ok(Some(text(draft, field.0, field.1)));
    }
    let number = args.number("number").or((draft.list("greetings").len() == 1).then_some(1));
    let (number, id) = greeting(draft, number)?;
    Ok(Some(text(draft, &called(number), &format!("greeting/{id}"))))
}

/// What it takes for the text in `place` to say something else.
fn write(draft: &Draft, place: &str, text: &str) -> Option<Change> {
    let text = text.trim();
    let value = match place {
        TAGS => tags_read(text).into(),
        place if is_keys(place) => match split(text) {
            none if none.is_empty() => Value::Null,
            keys => keys.into(),
        },
        // A greeting stays one of them even when there is nothing in it.
        place if text.is_empty() && !place.starts_with("greeting/") => Value::Null,
        _ => text.into(),
    };
    draft.changing(place, value)
}

fn field(args: &Args) -> Result<(&'static str, &'static str), String> {
    let asked = args.needed("field")?;
    let same = |name: &str| plain(name) == plain(asked);
    let found = FIELDS.iter().find(|(name, _, others)| same(name) || others.iter().any(|other| same(other)));
    found.map(|(name, place, _)| (*name, *place)).ok_or_else(|| {
        let names: Vec<&str> = FIELDS.iter().map(|(name, ..)| *name).collect();
        format!("A card has no field called {asked}. It has {}.", names.join(", "))
    })
}

/// A greeting by the number it has now: that, and its place in the draft.
fn greeting(draft: &Draft, number: Option<i64>) -> Result<(usize, &str), String> {
    let greetings = draft.list("greetings");
    let count = match greetings.len() {
        0 => return Err("The card has no alternate greetings yet. write_field adds one.".into()),
        1 => "one alternate greeting".to_owned(),
        several => format!("{several} alternate greetings"),
    };
    let Some(number) = number else { return Err(format!("The card has {count}. Say which with number.")) };
    let index = usize::try_from(number - 1).ok().filter(|index| *index < greetings.len());
    let index = index.ok_or_else(|| format!("There is no alternate greeting {number}. The card has {count}."))?;
    Ok((index + 1, greetings[index]))
}

/// The entry of the lorebook a model means, by its id.
fn entry<'a>(draft: &'a Draft, asked: Option<&str>) -> Result<&'a str, String> {
    let ids = draft.list("entries");
    let names = |ids: &[&str]| {
        listed(ids.iter().map(|id| entry_name(draft, id)).collect::<Vec<_>>().iter().map(|name| &**name))
    };
    let Some(asked) = asked.map(str::trim) else {
        return Err(match &ids[..] {
            [] => "The card has no lorebook entries yet. write_entry adds one.".into(),
            ids => format!("Say which with entry. There are {}.", names(ids)),
        });
    };
    match &entries(draft, asked)[..] {
        [one] => Ok(one),
        [] if ids.is_empty() => Err("The card has no lorebook entries yet. write_entry adds one.".into()),
        [] => Err(format!("There is no lorebook entry called “{asked}”. There are {}.", names(&ids))),
        several => Err(format!("Several entries are called that. Say which by its id: {}.", names(several))),
    }
}

/// The entries somebody can mean by this name.
fn entries<'a>(draft: &'a Draft, asked: &str) -> Vec<&'a str> {
    let ids = draft.list("entries");
    let by = |same: &dyn Fn(&str) -> bool| ids.iter().copied().filter(|id| same(id)).collect::<Vec<_>>();
    let wanted = plain(asked);
    let label = |id: &str| draft.entry(id).label();
    let mut found = by(&|id| label(id) == asked);
    if found.is_empty() {
        let same = |name: &str| !wanted.is_empty() && plain(name) == wanted;
        // An id is only ever asked for beside a name.
        found = by(&|id| same(&label(id)) || same(&entry_name(draft, id)));
    }
    found
}

/// An entry's name, and its id too when another has the same one.
fn entry_name(draft: &Draft, id: &str) -> String {
    let name = draft.entry(id).label();
    let twice = draft.entries().any(|other| other.id != id && other.label() == name);
    if twice { format!("“{name}” (id {id})") } else { format!("“{name}”") }
}

fn entry_called(draft: &Draft, id: &str) -> String {
    format!("lorebook entry {}", entry_name(draft, id))
}

fn called(number: usize) -> String {
    format!("alternate greeting {number}")
}

/// What each greeting is numbered, for after that changed.
fn numbers(draft: &Draft) -> String {
    let greetings = draft.list("greetings");
    if greetings.is_empty() {
        return "There are no alternate greetings now.".into();
    }
    let each = greetings.iter().enumerate().map(|(index, id)| {
        let text = draft.text(&format!("greeting/{id}"));
        format!("{} {}", index + 1, if text.is_empty() { "(empty)".into() } else { beginning(text) })
    });
    format!("The alternate greetings are now: {}.", each.collect::<Vec<_>>().join(", "))
}

fn tags_shown(tags: &[&str]) -> String {
    tags.join(if tags.iter().any(|tag| tag.contains(',')) { "\n" } else { ", " })
}

fn tags_read(text: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for tag in text.split(if text.contains('\n') { '\n' } else { ',' }) {
        let tag = tag.trim().trim_start_matches(['-', '*', '•', '#']).trim();
        if !tag.is_empty() && !tags.iter().any(|other| other.to_lowercase() == tag.to_lowercase()) {
            tags.push(tag.into());
        }
    }
    tags
}

pub(super) fn run(name: &str, args: &Args, bench: &Bench<'_>) -> Outcome {
    let draft = bench.draft;
    match name {
        "read_field" => Ok(Done::Told(match named(draft, args)? {
            None => show(draft),
            Some(text) if text.says.is_empty() => format!("{} is empty.", text.what),
            Some(text) => text.says,
        })),
        "edit_field" => {
            let everywhere = args.flag("everywhere").unwrap_or_default();
            let mut among = Among { whole: "the card", which: "field", texts: texts(draft, everywhere) };
            let among_several = |name: &str, which: &str, list: &str| {
                args.get("field").is_some()
                    && args.get(which).is_none()
                    && draft.list(list).len() > 1
                    && field(args).is_ok_and(|field| field.0 == name)
            };
            let named = if among_several(GREETING, "number", "greetings") {
                among.texts.retain(|text| text.place.starts_with("greeting/"));
                among = Among { whole: "any alternate greeting", which: "number", ..among };
                None
            } else if among_several(ENTRY, "entry", "entries") {
                among.texts.retain(|text| text.place.starts_with("entry/"));
                among = Among { whole: "any lorebook entry", which: "entry", ..among };
                None
            } else {
                named(draft, args)?
            };
            let edited = edited(among, named, args)?;
            let mut what: Vec<&str> = edited.iter().map(|(text, _)| &*text.what).collect();
            what.dedup();
            let what = listed(what.into_iter());
            let changes = edited.iter().filter_map(|(text, says)| write(draft, &text.place, says));
            Ok(Done::edit(&what, changes, format!("{what} changed.")))
        }
        "write_field" if field(args)?.0 == ENTRY => {
            args.needed("text")?;
            write_entry(args, bench)
        }
        "write_field" => {
            let words = meant(args.needed("text")?);
            let greetings = draft.list("greetings");
            let another = args.number("number").is_none_or(|number| number == greetings.len() as i64 + 1);
            if another && field(args)?.0 == GREETING {
                return Ok(add_greeting(draft, &words, bench.edit));
            }
            let Some(Text { what, place, .. }) = named(draft, args)? else { return Err(left_out("field")) };
            unseen(bench, &what, &place)?;
            Ok(Done::edit(&what, write(draft, &place, &words), format!("{what} written.")))
        }
        "remove_greeting" => {
            let (number, id) = greeting(draft, args.number("number"))?;
            let left: Vec<&str> = draft.list("greetings").into_iter().filter(|other| *other != id).collect();
            let changes = [draft.changing("greetings", left), draft.changing(format!("greeting/{id}"), Value::Null)];
            Ok(arranged(draft, format!("removing {}", called(number)), changes))
        }
        "move_greeting" => {
            let (number, id) = greeting(draft, args.number("number"))?;
            let (to, _) = greeting(draft, args.number("to"))?;
            let mut greetings = draft.list("greetings");
            greetings.retain(|other| *other != id);
            greetings.insert(to - 1, id);
            Ok(arranged(draft, format!("moving {}", called(number)), [draft.changing("greetings", greetings)]))
        }
        "write_entry" => write_entry(args, bench),
        "remove_entry" => {
            let id = entry(draft, Some(args.needed("entry")?))?;
            let what = entry_called(draft, id);
            let left: Vec<&str> = draft.list("entries").into_iter().filter(|other| *other != id).collect();
            let parts = draft.under(&part_of(id, "")).into_iter().map(|place| draft.changing(place, Value::Null));
            let changes = std::iter::once(draft.changing("entries", left)).chain(parts).flatten();
            Ok(Done::edit(format!("removing {what}"), changes, format!("{what} removed.")))
        }
        _ => Err(format!("{name} can't be used on a card.")),
    }
}

/// Writing over words the model has never seen would undo somebody's work.
fn unseen(bench: &Bench<'_>, what: &str, place: &str) -> Result<(), String> {
    if bench.draft.get(place) == bench.seen.get(place) {
        return Ok(());
    }
    Err(format!(
        "The user has just changed {what}, so it wasn't written over. What they changed comes with this answer. Take it \
         in, and write again if it is still needed."
    ))
}

/// Writes an entry of the lorebook, or as much of one as was asked for.
fn write_entry(args: &Args, bench: &Bench<'_>) -> Outcome {
    let draft = bench.draft;
    let asked = args.needed("entry")?.trim();
    if asked.is_empty() {
        return Err("An entry needs a name.".into());
    }
    let new = format!("new-{}", bench.edit);
    let id = if entries(draft, asked).is_empty() { &*new } else { entry(draft, Some(asked))? };
    let is_new = id == new;
    let text = args.text("text").map(|text| meant(text).trim().to_owned());
    let keys = args.get("keys").map(keys_read);
    if is_new && text.is_none() {
        return Err(match &draft.list("entries")[..] {
            [] => left_out("text"),
            _ => entry(draft, Some(asked)).unwrap_err() + " A new one needs its text.",
        });
    }
    // Without any, nothing would ever bring it in.
    let always = args.flag("always").unwrap_or_else(|| draft.entry(id).always);
    if is_new && !always && keys.as_ref().is_none_or(Vec::is_empty) {
        return Err(left_out("keys"));
    }
    if text.is_some() && !is_new {
        unseen(bench, &entry_called(draft, id), &part_of(id, "text"))?;
    }
    let mut changes: Vec<Change> = Vec::new();
    let mut told: Vec<&str> = Vec::new();
    let mut change = |part: &str, value: Value, news: &'static str| {
        if let Some(change) = draft.changing(part_of(id, part), value) {
            changes.push(change);
            told.push(news);
        }
    };
    let name = args.text("new_name").map(str::trim).filter(|name| !name.is_empty());
    if let Some(name) = name.or(is_new.then_some(asked)) {
        change("name", name.into(), "its name");
    }
    if let Some(keys) = keys {
        change("keys", if keys.is_empty() { Value::Null } else { keys.into() }, "its keys");
    }
    if let Some(text) = text {
        change("text", if text.is_empty() { Value::Null } else { text.into() }, "its text");
    }
    let flag = |on: bool| if on { Value::Bool(true) } else { Value::Null };
    if let Some(always) = args.flag("always") {
        change("always", flag(always), if always { "it always goes in" } else { "it waits for its keys" });
    }
    if let Some(on) = args.flag("on") {
        change("off", flag(!on), if on { "switched on" } else { "switched off" });
    }
    if is_new {
        let mut ids = draft.list("entries");
        ids.push(id);
        changes.extend(draft.changing("entries", ids));
        return Ok(Done::edit(
            format!("the new lorebook entry “{asked}”"),
            changes,
            format!("lorebook entry “{asked}” added."),
        ));
    }
    let what = entry_called(draft, id);
    let told = listed(told.into_iter());
    Ok(Done::edit(&what, changes, format!("{what} changed: {told}.")))
}

/// The keys a model gave: a list of them, or a line of them, which comes as a list of one.
fn keys_read(keys: &Value) -> Vec<String> {
    let lines = keys.as_array().map_or(std::slice::from_ref(keys), Vec::as_slice);
    let mut read: Vec<String> = lines.iter().filter_map(Value::as_str).flat_map(split).collect();
    let mut seen = std::collections::HashSet::new();
    read.retain(|key| seen.insert(key.to_lowercase()));
    read
}

/// A greeting keeps the name it is given here for as long as the session lasts, whatever number it
/// has. No two edits have the same number, so no two greetings have the same name.
fn add_greeting(draft: &Draft, text: &str, edit: u32) -> Done {
    let id = format!("new-{edit}");
    let mut greetings = draft.list("greetings");
    greetings.push(&id);
    let number = greetings.len();
    let changes = [draft.changing(format!("greeting/{id}"), text.trim()), draft.changing("greetings", greetings)];
    Done::edit(called(number), changes.into_iter().flatten(), format!("{} added.", called(number)))
}

fn arranged(draft: &Draft, what: String, changes: impl IntoIterator<Item = Option<Change>>) -> Done {
    let changes: Vec<Change> = changes.into_iter().flatten().collect();
    let mut then = draft.clone();
    changes.iter().for_each(|change| then.make(change));
    Done::edit(what, changes, numbers(&then))
}

/// All of a card, field by field.
pub(super) fn show(draft: &Draft) -> String {
    let mut shown: Vec<String> = Vec::new();
    let mut empty: Vec<&str> = Vec::new();
    for (name, place, _) in FIELDS {
        if name == GREETING {
            let greetings = draft.list("greetings");
            if greetings.is_empty() {
                empty.push(name);
            }
            shown.extend(greetings.into_iter().enumerate().map(|(index, id)| {
                let text = draft.text(&format!("greeting/{id}"));
                format!("<field name=\"{name}\" number=\"{}\">\n{text}\n</field>", index + 1)
            }));
            continue;
        }
        if name == ENTRY {
            let ids = draft.list("entries");
            if ids.is_empty() {
                empty.push(name);
            }
            shown.extend(ids.into_iter().map(|id| entry_shown(draft, id)));
            continue;
        }
        match text(draft, name, place).says {
            says if says.is_empty() => empty.push(name),
            says => shown.push(format!("<field name=\"{name}\">\n{says}\n</field>")),
        }
    }
    if !empty.is_empty() {
        shown.push(format!("Empty: {}.", empty.join(", ")));
    }
    shown.join("\n")
}

/// What an entry is, without what it says.
fn entry_about(draft: &Draft, id: &str) -> String {
    let entry = draft.entry(id);
    let mut about = format!("name=\"{}\"", entry.label());
    if entry_name(draft, id) != format!("“{}”", entry.label()) {
        about.push_str(&format!(" id=\"{id}\""));
    }
    about.push_str(&format!(" keys=\"{}\"", join(&entry.keys)));
    if entry.always {
        about.push_str(" always");
    }
    if entry.off {
        about.push_str(" off");
    }
    about
}

fn entry_shown(draft: &Draft, id: &str) -> String {
    format!("<{ENTRY} {}>\n{}\n</{ENTRY}>", entry_about(draft, id), draft.entry(id).text)
}

/// What somebody else changed, a sentence or more for each.
pub(super) fn news(seen: &Draft, now: &Draft) -> Vec<String> {
    let mut news = Vec::new();
    for (name, place, _) in FIELDS.iter().filter(|(name, ..)| ![GREETING, ENTRY].contains(name)) {
        let (before, after) = (text(seen, name, place).says, text(now, name, place).says);
        if before == after {
            continue;
        }
        news.push(match *place {
            TAGS if after.is_empty() => "The user took out all of the tags.".into(),
            TAGS => format!("The user changed the tags. They are now: {after}"),
            "name" if !after.is_empty() => format!("The user changed the name to “{after}”."),
            _ => text_news(name, &before, &after),
        });
    }
    let (before, after) = (seen.list("greetings"), now.list("greetings"));
    for (index, id) in after.iter().enumerate() {
        let place = format!("greeting/{id}");
        let (was, is) = (seen.text(&place), now.text(&place));
        if !before.contains(id) {
            news.push(format!("The user added {}:\n<text>\n{is}\n</text>", called(index + 1)));
        } else if was != is {
            news.push(text_news(&called(index + 1), was, is));
        }
    }
    if before != after {
        let gone = before.iter().filter(|id| !after.contains(id)).count();
        let took = match gone {
            0 => String::new(),
            1 => "The user took out an alternate greeting. ".into(),
            several => format!("The user took out {several} alternate greetings. "),
        };
        news.push(took + &numbers(now));
    }
    let (before, after) = (seen.list("entries"), now.list("entries"));
    news.extend(
        before
            .iter()
            .filter(|id| !after.contains(id))
            .map(|id| format!("The user took out {}.", entry_called(seen, id))),
    );
    for id in after {
        if !before.contains(&id) {
            news.push(format!("The user added a lorebook entry:\n{}", entry_shown(now, id)));
            continue;
        }
        let (was, is) = (seen.entry(id), now.entry(id));
        let what = entry_called(now, id);
        if was.text != is.text {
            news.push(text_news(&what, was.text, is.text));
        }
        if (was.name, &was.keys, was.always, was.off) != (is.name, &is.keys, is.always, is.off) {
            let what = entry_called(seen, id);
            news.push(format!("The user changed {what}. It is now <{ENTRY} {}>.", entry_about(now, id)));
        }
    }
    news
}
