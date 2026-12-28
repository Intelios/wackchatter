//! What a Co-Creator can do to a character card.

use jiff::civil::Date;
use serde_json::{Value, json};
use wackchatter_story::draft::lore::place as part_of;
use wackchatter_story::draft::{Change, Draft, Update};
use wackchatter_story::lore::{join, split};
use wackcore::ToolDef;

use super::tools::{
    Among, Args, Bench, Done, Outcome, Text, beginning, edited, left_out, listed, meant, news as text_news, plain, tool,
};

/// A card's fields by the names the model uses, where each is in a draft, and what models that
/// know other formats call them.
const FIELDS: [(&str, &str, &[&str]); 16] = [
    ("name", "name", &[]),
    ("description", "description", &[]),
    ("personality", "personality", &[]),
    ("scenario", "scenario", &[]),
    (GREETING, "greetings", &["greetings"]),
    ("example_dialogue", "mes_example", &["mes_example", "example_dialog", "message_example", "examples"]),
    ("tags", TAGS, &["tag"]),
    ("creator_notes", "creator_notes", &["creator_note", "notes"]),
    ("system_prompt", "system_prompt", &[]),
    ("post_history_instructions", "post_history_instructions", &["post_history", "jailbreak"]),
    (ENTRY, "entries", &["entry", "lorebook", "lorebook_entries", "character_book", "world_info"]),
    (UPDATE, "updates", &["updates", "changelog", "change_log"]),
    ("creator", "creator", &["author"]),
    ("version", "character_version", &["character_version"]),
    ("nickname", "nickname", &[]),
    ("source", "source", &["sources"]),
];

/// What a chat can begin with. They are counted as the person sees them: the first message is the first.
const GREETING: &str = "greeting";
/// What other formats call the first message, and all the others.
const FIRST: [&str; 5] = ["first_message", "first_mes", "first_msg", "opening", "opening_message"];
const OTHERS: [&str; 4] = ["alternate_greeting", "alternate_greetings", "alt_greeting", "alt_greetings"];
/// An entry of the card's changelog. The newest is the first.
const UPDATE: &str = "update";
/// An entry of the card's own lorebook. They go by their names.
const ENTRY: &str = "lorebook_entry";
const TAGS: &str = "tags";
const SOURCE: &str = "source";

pub(super) fn tools() -> Vec<ToolDef> {
    let names: Vec<&str> = FIELDS.iter().map(|(name, ..)| *name).collect();
    let field = json!({ "type": "string", "enum": names });
    // An entry is more than a text, so it has a tool of its own to be written with.
    let written: Vec<&str> = names.iter().copied().filter(|name| *name != ENTRY).collect();
    let number = json!({ "type": "integer", "description": "Which greeting, from 1, or which update. Greeting 1 is the first message. Leave it out for any other field." });
    let entry = json!({ "type": "string", "description": "Which lorebook entry, by its name. Leave it out for any other field." });
    let greeting = json!({ "type": "integer", "description": "Which greeting. Greeting 1 is the first message." });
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
            "Write a whole field, in place of anything that is in it. For a greeting, leave out the number to add another one.",
            json!({ "field": { "type": "string", "enum": written }, "number": number, "text": { "type": "string", "description": "All of what the field should say." } }),
            &["field", "text"],
        ),
        tool(
            "remove_greeting",
            "Take out a greeting. The first message can't be, only another one put in its place.",
            json!({ "number": greeting }),
            &["number"],
        ),
        tool(
            "move_greeting",
            "Put a greeting somewhere else among them.",
            json!({ "number": greeting, "to": { "type": "integer", "description": "The number it should have. At 1 it is the first message, and the one that was comes after it." } }),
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
        tool(
            "write_update",
            "Write an entry of the card's changelog. Leave out the number to add one on top, where the newest is. Of one that is there, only what you give changes.",
            json!({
                "number": { "type": "integer", "description": "Which update, from 1 for the newest." },
                "label": { "type": "string", "description": "A version, a date or a title. A new one has today's date when this is left out." },
                "text": { "type": "string", "description": "All of what it should say." },
            }),
            &[],
        ),
        tool(
            "remove_update",
            "Take an entry out of the card's changelog.",
            json!({ "number": { "type": "integer", "description": "Which update, from 1 for the newest." } }),
            &["number"],
        ),
    ]
}

fn text(draft: &Draft, what: &str, place: &str) -> Text {
    let says = match place {
        TAGS | SOURCE => tags_shown(&draft.list(place)),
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
            (1..=count(draft)).filter_map(|n| Some(text(draft, &called(n), &greeting_place(draft, n)?))).collect()
        }
        UPDATE => {
            let updates = draft.list("updates").into_iter().enumerate();
            updates.map(|(index, id)| text(draft, &update_called(index + 1), &format!("update/{id}/text"))).collect()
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
fn named(bench: &Bench<'_>, args: &Args) -> Result<Option<Text>, String> {
    let draft = bench.draft;
    // Without a name for it, a number is a greeting's, and only the lorebook has entries.
    let field = match args.get("field") {
        None if args.text("entry").is_some() => (ENTRY, "entries"),
        None if args.number("number").is_none() => return Ok(None),
        None => (GREETING, "greetings"),
        Some(_) => field(args)?,
    };
    Ok(Some(match field.0 {
        ENTRY => {
            let ids = draft.list("entries");
            let id = match (args.text("entry"), &ids[..]) {
                (None, [only]) => only,
                (asked, _) => entry(draft, asked)?,
            };
            text(draft, &entry_called(draft, id), &part_of(id, "text"))
        }
        GREETING => {
            let (number, place) = greeting(bench, meant_greeting(bench, args))?;
            text(draft, &called(number), &place)
        }
        UPDATE => {
            let (number, id) = update(bench, args.number("number"))?;
            text(draft, &update_called(number), &format!("update/{id}/text"))
        }
        _ => text(draft, field.0, field.1),
    }))
}

/// Which greeting a model means. The first message can go by its own name, and the only one by none.
fn meant_greeting(bench: &Bench<'_>, args: &Args) -> Option<i64> {
    if is_called(args, &FIRST) {
        return Some(1);
    }
    args.number("number").or((count(bench.seen) == 1).then_some(1))
}

/// Whether the field goes by one of these names.
fn is_called(args: &Args, names: &[&str]) -> bool {
    args.text("field").is_some_and(|asked| names.iter().any(|name| plain(name) == plain(asked)))
}

/// What it takes for the text in `place` to say something else.
fn write(draft: &Draft, place: &str, text: &str) -> Option<Change> {
    let text = text.trim();
    let value = match place {
        TAGS | SOURCE => tags_read(text).into(),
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
    let found = found.or_else(|| {
        FIELDS.iter().find(|(name, ..)| *name == GREETING && FIRST.iter().chain(&OTHERS).any(|other| same(other)))
    });
    found.map(|(name, place, _)| (*name, *place)).ok_or_else(|| {
        let names: Vec<&str> = FIELDS.iter().map(|(name, ..)| *name).collect();
        format!("A card has no field called {asked}. It has {}.", names.join(", "))
    })
}

/// How many greetings there are. A card always has the first message, even when that says nothing yet.
fn count(draft: &Draft) -> usize {
    draft.list("greetings").len() + 1
}

/// Where in a draft the greeting with this number is.
fn greeting_place(draft: &Draft, number: usize) -> Option<String> {
    match number {
        0 => None,
        1 => Some("first_mes".into()),
        _ => draft.list("greetings").get(number - 2).map(|id| format!("greeting/{id}")),
    }
}

/// The greeting a model means by a number: the number it has now, and its place in the draft. The person
/// may have moved it since the model was shown them, so it is looked for among those.
fn greeting(bench: &Bench<'_>, number: Option<i64>) -> Result<(usize, String), String> {
    let has = match count(bench.seen) {
        1 => "only the first message, which is greeting 1".to_owned(),
        several => format!("{several} greetings, and greeting 1 is the first message"),
    };
    let Some(number) = number else { return Err(format!("The card has {has}. Say which with number.")) };
    let place = usize::try_from(number).ok().and_then(|number| greeting_place(bench.seen, number));
    let place = place.ok_or_else(|| format!("There is no greeting {number}. The card has {has}."))?;
    let now = (1..=count(bench.draft)).find(|now| greeting_place(bench.draft, *now).as_ref() == Some(&place));
    now.map(|now| (now, place)).ok_or_else(|| gone(&format!("greeting {number}")))
}

/// The same for an update, and its id.
fn update<'a>(bench: &Bench<'a>, number: Option<i64>) -> Result<(usize, &'a str), String> {
    let updates = bench.seen.list("updates");
    let has = match updates.len() {
        0 => return Err("The card has no updates yet. write_update adds one.".into()),
        1 => "one update".to_owned(),
        several => format!("{several} updates"),
    };
    let number = number.or((updates.len() == 1).then_some(1));
    let Some(number) = number else { return Err(format!("The card has {has}. Say which with number.")) };
    let id = usize::try_from(number - 1).ok().and_then(|index| updates.get(index).copied());
    let id = id.ok_or_else(|| format!("There is no update {number}. The card has {has}."))?;
    let now = bench.draft.list("updates").iter().position(|other| *other == id);
    now.map(|index| (index + 1, id)).ok_or_else(|| gone(&format!("update {number}")))
}

fn gone(what: &str) -> String {
    format!("The user has just taken out {what}, so nothing was done.")
}

/// What to add for a model that knows what stands in `place` by another number.
fn renumbered(bench: &Bench<'_>, place: &str) -> &'static str {
    let mut parts = place.split('/');
    let list = match parts.next() {
        Some("greeting") => "greetings",
        Some("update") => "updates",
        _ => return "",
    };
    let id = parts.next().unwrap_or_default();
    let at = |draft: &Draft| draft.list(list).iter().position(|other| *other == id);
    if at(bench.seen).is_some_and(|was| Some(was) != at(bench.draft)) {
        " The user has moved it, so it has another number now."
    } else {
        ""
    }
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
    if number == 1 { "greeting 1, the first message".into() } else { format!("greeting {number}") }
}

fn update_called(number: usize) -> String {
    format!("update {number}")
}

/// What each greeting is numbered, for after that changed.
fn numbers(draft: &Draft) -> String {
    let each = (1..=count(draft)).filter_map(|number| {
        let place = greeting_place(draft, number)?;
        let text = draft.text(&place);
        Some(format!("{number} {}", if text.is_empty() { "(empty)".into() } else { beginning(text) }))
    });
    format!("The greetings are now: {}.", each.collect::<Vec<_>>().join(", "))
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
        "read_field" => Ok(Done::Told(match named(bench, args)? {
            None => show(draft),
            Some(text) if text.says.is_empty() => format!("{} is empty.", text.what),
            Some(text) => text.says,
        })),
        "edit_field" => {
            let everywhere = args.flag("everywhere").unwrap_or_default();
            let mut among = Among { whole: "the card", which: "field", texts: texts(draft, everywhere) };
            let among_several = |name: &str, which: &str, list: &str, several: usize| {
                args.get("field").is_some()
                    && args.get(which).is_none()
                    && !is_called(args, &FIRST)
                    && draft.list(list).len() >= several
                    && field(args).is_ok_and(|field| field.0 == name)
            };
            let named = if among_several(GREETING, "number", "greetings", 1) {
                among.texts.retain(|text| text.place == "first_mes" || text.place.starts_with("greeting/"));
                among = Among { whole: "any greeting", which: "number", ..among };
                None
            } else if among_several(UPDATE, "number", "updates", 2) {
                among.texts.retain(|text| text.place.starts_with("update/"));
                among = Among { whole: "any update", which: "number", ..among };
                None
            } else if among_several(ENTRY, "entry", "entries", 2) {
                among.texts.retain(|text| text.place.starts_with("entry/"));
                among = Among { whole: "any lorebook entry", which: "entry", ..among };
                None
            } else {
                named(bench, args)?
            };
            let edited = edited(among, named, args)?;
            let mut what: Vec<&str> = edited.iter().map(|(text, _)| &*text.what).collect();
            what.dedup();
            let what = listed(what.into_iter());
            let changes = edited.iter().filter_map(|(text, says)| write(draft, &text.place, says));
            let moved = edited.iter().map(|(text, _)| renumbered(bench, &text.place)).max().unwrap_or_default();
            Ok(Done::edit(&what, changes, format!("{what} changed.{moved}")))
        }
        "write_field" if field(args)?.0 == ENTRY => {
            args.needed("text")?;
            write_entry(args, bench)
        }
        "write_field" => {
            let words = meant(args.needed("text")?);
            let field = field(args)?.0;
            if field == GREETING && !is_called(args, &FIRST) {
                let next = count(bench.seen) + 1;
                let has_first = [draft, bench.seen].iter().any(|draft| !draft.get("first_mes").is_null());
                match args.number("number") {
                    // Until there is a first message, that is what anybody means.
                    None if has_first => return Ok(add_greeting(draft, &words, bench.edit)),
                    None => {}
                    Some(number) if number == next as i64 => return Ok(add_greeting(draft, &words, bench.edit)),
                    Some(1) if is_called(args, &OTHERS) => {
                        return Err("Greeting 1 is the first message. The others are counted from 2.".into());
                    }
                    Some(_) => {}
                }
            }
            let first = || text(draft, &called(1), "first_mes");
            let whole =
                if field == GREETING && args.number("number").is_none() { Some(first()) } else { named(bench, args)? };
            let Some(Text { what, place, .. }) = whole else { return Err(left_out("field")) };
            let moved = renumbered(bench, &place);
            Ok(Done::edit(&what, write(draft, &place, &words), format!("{what} written.{moved}")))
        }
        "remove_greeting" => {
            let (number, place) = greeting(bench, args.number("number"))?;
            let Some(id) = place.strip_prefix("greeting/") else {
                return Err(
                    "Greeting 1 is the first message, and a card always has one. Move another greeting to 1, or \
                            write it again."
                        .into(),
                );
            };
            let left: Vec<&str> = draft.list("greetings").into_iter().filter(|other| *other != id).collect();
            let changes = [draft.changing("greetings", left), draft.changing(place.as_str(), Value::Null)];
            Ok(arranged(draft, format!("removing {}", called(number)), changes))
        }
        "move_greeting" => {
            let (number, place) = greeting(bench, args.number("number"))?;
            let (to, _) = greeting(bench, args.number("to"))?;
            // Between which of them it should go can't be told once there are others, and the first message
            // changes places with another without any of them having another number.
            if ["greetings", &place].iter().any(|place| draft.get(place) != bench.seen.get(place)) {
                return Err(
                    "The user has just changed the greetings, so none was moved. What they changed comes with \
                            this answer. Take it in, and make the call again if it is still needed."
                        .into(),
                );
            }
            Ok(arranged(draft, format!("moving greeting {number}"), moving(draft, number, to)))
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
        "write_update" => write_update(args, bench),
        "remove_update" => {
            let (number, id) = update(bench, args.number("number"))?;
            let left: Vec<&str> = draft.list("updates").into_iter().filter(|other| *other != id).collect();
            let parts = ["label", "text"].map(|part| draft.changing(format!("update/{id}/{part}"), Value::Null));
            let changes = std::iter::once(draft.changing("updates", left)).chain(parts).flatten();
            let what = update_called(number);
            Ok(Done::edit(format!("removing {what}"), changes, format!("{what} removed.")))
        }
        _ => Err(format!("{name} can't be used on a card.")),
    }
}

/// What it takes to put a greeting somewhere else. The first message has no name of its own in a draft, so
/// whoever comes to it or leaves it changes what stands there.
fn moving(draft: &Draft, number: usize, to: usize) -> Vec<Option<Change>> {
    let ids = draft.list("greetings");
    let mut order: Vec<Option<&str>> = std::iter::once(None).chain(ids.iter().copied().map(Some)).collect();
    let moved = order.remove(number - 1);
    order.insert(to - 1, moved);
    let Some(first) = order.remove(0) else {
        // It is still the first.
        let ids: Vec<&str> = order.into_iter().flatten().collect();
        return vec![draft.changing("greetings", ids)];
    };
    // The one that was the first goes on under the name of the one that is now.
    let ids: Vec<&str> = order.into_iter().map(|id| id.unwrap_or(first)).collect();
    let place = format!("greeting/{first}");
    let (was, is) = (draft.text("first_mes").to_owned(), draft.get(&place).clone());
    vec![draft.changing("first_mes", is), draft.changing(place, was), draft.changing("greetings", ids)]
}

/// Writes an update, or as much of one as was asked for.
fn write_update(args: &Args, bench: &Bench<'_>) -> Outcome {
    let draft = bench.draft;
    let text = args.text("text").map(|text| meant(text).trim().to_owned());
    let label = args.text("label").map(|label| label.trim().to_owned());
    let there = args.number("number").map(|number| update(bench, Some(number))).transpose()?;
    let worth = |says: String| if says.is_empty() { Value::Null } else { says.into() };
    let Some((number, id)) = there else {
        let Some(text) = text.filter(|text| !text.is_empty()) else { return Err(left_out("text")) };
        let id = format!("new-{}", bench.edit);
        let label = label.unwrap_or_else(|| stamp(draft, bench.today));
        let mut ids = draft.list("updates");
        ids.insert(0, &id);
        let changes = [
            draft.changing(format!("update/{id}/text"), text),
            draft.changing(format!("update/{id}/label"), worth(label)),
            draft.changing("updates", ids),
        ];
        return Ok(Done::edit(
            update_called(1),
            changes.into_iter().flatten(),
            "update 1 added, on top of the others.",
        ));
    };
    let what = update_called(number);
    if text.is_none() && label.is_none() {
        return Err(left_out("text"));
    }
    let moved = renumbered(bench, &format!("update/{id}"));
    let text = text.and_then(|text| draft.changing(format!("update/{id}/text"), worth(text)));
    let label = label.and_then(|label| draft.changing(format!("update/{id}/label"), worth(label)));
    Ok(Done::edit(&what, text.into_iter().chain(label), format!("{what} written.{moved}")))
}

/// Today, as the other updates have it: the month comes first where it does there.
fn stamp(draft: &Draft, today: Date) -> String {
    const DAY: &str = "%-d %b %Y";
    const MONTH: &str = "%b %-d, %Y";
    let month_first = draft.updates().any(|update| Date::strptime(MONTH, update.label).is_ok());
    today.strftime(if month_first { MONTH } else { DAY }).to_string()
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
    if is_new && !always && keys.as_ref().is_none_or(Vec::is_empty) && !bench.half {
        return Err(left_out("keys"));
    }
    if !args.says_more_than("entry") {
        return Err(format!("Nothing says what to change about {}, so nothing was done.", entry_called(draft, id)));
    }
    let mut changes: Vec<Change> = Vec::new();
    let mut told: Vec<&str> = Vec::new();
    let mut change = |part: &str, value: Value, news: &'static str| {
        if let Some(change) = draft.changing(part_of(id, part), value) {
            changes.push(change);
            told.push(news);
        }
    };
    let name = if is_new { asked.to_owned() } else { draft.entry(id).label() };
    if let Some(name) = args.new_name(&name).or(is_new.then_some(asked)) {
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
    let number = greetings.len() + 1;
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
    let (mut shown, empty) = fields(draft);
    if !empty.is_empty() {
        shown.push(format!("Empty: {}.", empty.join(", ")));
    }
    shown.join("\n")
}

/// Only what says something.
pub(super) fn show_only(draft: &Draft) -> String {
    fields(draft).0.join("\n")
}

/// The fields of a card as a model reads them, and which are empty.
fn fields(draft: &Draft) -> (Vec<String>, Vec<&'static str>) {
    let mut shown: Vec<String> = Vec::new();
    let mut empty: Vec<&str> = Vec::new();
    for (name, place, _) in FIELDS {
        if name == GREETING {
            for number in 1..=count(draft) {
                let place = greeting_place(draft, number).unwrap_or_default();
                match draft.text(&place) {
                    "" if number == 1 => empty.push("greeting 1 (the first message)"),
                    text => shown.push(format!("<field name=\"{name}\" number=\"{number}\">\n{text}\n</field>")),
                }
            }
            continue;
        }
        if name == UPDATE {
            if draft.list("updates").is_empty() {
                empty.push(name);
            }
            shown.extend(draft.updates().enumerate().map(|(index, update)| update_shown(index + 1, update)));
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
    (shown, empty)
}

fn update_shown(number: usize, update: Update<'_>) -> String {
    let label = if update.label.is_empty() { String::new() } else { format!(" label=\"{}\"", update.label) };
    format!("<{UPDATE} number=\"{number}\"{label}>\n{}\n</{UPDATE}>", update.text)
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
    for (name, place, _) in FIELDS.iter().filter(|(name, ..)| ![GREETING, ENTRY, UPDATE].contains(name)) {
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
    let (was, is) = (seen.text("first_mes"), now.text("first_mes"));
    if was != is {
        news.push(text_news(&called(1), was, is));
    }
    let (before, after) = (seen.list("greetings"), now.list("greetings"));
    for (index, id) in after.iter().enumerate() {
        let place = format!("greeting/{id}");
        let (was, is) = (seen.text(&place), now.text(&place));
        if !before.contains(id) {
            news.push(format!("The user added {}:\n<text>\n{is}\n</text>", called(index + 2)));
        } else if was != is {
            news.push(text_news(&called(index + 2), was, is));
        }
    }
    if before != after {
        let gone = before.iter().filter(|id| !after.contains(id)).count();
        let took = match gone {
            0 => String::new(),
            1 => "The user took out a greeting. ".into(),
            several => format!("The user took out {several} greetings. "),
        };
        news.push(took + &numbers(now));
    }
    let changelog = |draft: &Draft| -> Vec<String> {
        draft.updates().enumerate().map(|(index, update)| update_shown(index + 1, update)).collect()
    };
    if changelog(seen) != changelog(now) {
        // There is never much of it, and which of them has which number says itself.
        news.push(match changelog(now) {
            none if none.is_empty() => "The user took out all of the updates.".into(),
            all => format!("The user changed the updates. They are now:\n{}", all.join("\n")),
        });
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
