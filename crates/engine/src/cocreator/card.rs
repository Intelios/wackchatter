//! What a Co-Creator can do to a character card.

use serde_json::{Value, json};
use wackchatter_story::draft::{Change, Draft};
use wackcore::ToolDef;

use super::tools::{Args, Bench, Done, Outcome, beginning, meant, news as text_news, plain, quoted, reference, tool};

/// A card's fields by the names the model uses, where each is in a draft, and what models that
/// know other formats call them.
const FIELDS: [(&str, &str, &[&str]); 11] = [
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
];

const GREETING: &str = "alternate_greeting";
const TAGS: &str = "tags";

pub(super) fn tools() -> Vec<ToolDef> {
    let names: Vec<&str> = FIELDS.iter().map(|(name, ..)| *name).collect();
    let field = json!({ "type": "string", "enum": names });
    let number = json!({ "type": "integer", "description": "Which alternate greeting, from 1. Leave it out for any other field." });
    let greeting = json!({ "type": "integer", "description": "Which alternate greeting, from 1." });
    vec![
        tool(
            "read_field",
            "Read a field of the card as it is now, or the whole card when no field is given. You only need it when you have lost track of what a field says.",
            json!({ "field": field, "number": number }),
            &[],
        ),
        tool(
            "edit_field",
            "Change part of a field: old_text makes way for new_text, and the rest stays as it is.",
            json!({
                "field": field,
                "number": number,
                "old_text": { "type": "string", "description": "The words to replace, copied from the field. Just enough of them to find the place." },
                "new_text": { "type": "string", "description": "What to put there instead. Empty takes the words out." },
                "everywhere": { "type": "boolean", "description": "Change every place that says old_text, such as a name. Otherwise there must be only one." },
            }),
            &["field", "old_text", "new_text"],
        ),
        tool(
            "write_field",
            "Write a whole field, in place of anything that is in it. For alternate_greeting, leave out the number to add a new one.",
            json!({ "field": field, "number": number, "text": { "type": "string", "description": "All of what the field should say." } }),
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
            "read_example",
            "Read one of the example cards the user picked for this session.",
            json!({ "card": { "type": "string", "description": "Its name." } }),
            &["card"],
        ),
    ]
}

/// A text of the card: what to call it, and where it is in the draft.
struct Spot {
    what: String,
    place: String,
}

impl Spot {
    fn of(draft: &Draft, args: &Args) -> Result<Self, String> {
        let field = field(args)?;
        if field.0 != GREETING {
            return Ok(Self { what: field.0.into(), place: field.1.into() });
        }
        let greetings = draft.list("greetings");
        let number = args.number("number").or((greetings.len() == 1).then_some(1));
        let (number, id) = greeting(draft, number)?;
        Ok(Self { what: called(number), place: format!("greeting/{id}") })
    }

    fn text(&self, draft: &Draft) -> String {
        if self.place == TAGS { tags_shown(&draft.list(TAGS)) } else { draft.text(&self.place).to_owned() }
    }

    /// What it takes for this to say `text`.
    fn write(&self, draft: &Draft, text: &str) -> Option<Change> {
        let text = text.trim();
        let value = match self.place.as_str() {
            TAGS => tags_read(text).into(),
            // A greeting stays one of them even when there is nothing in it.
            place if text.is_empty() && !place.starts_with("greeting/") => Value::Null,
            _ => text.into(),
        };
        draft.changing(&*self.place, value)
    }
}

fn field(args: &Args) -> Result<&'static (&'static str, &'static str, &'static [&'static str]), String> {
    let asked = args.needed("field")?;
    let same = |name: &str| plain(name) == plain(asked);
    let found = FIELDS.iter().find(|(name, _, others)| same(name) || others.iter().any(|other| same(other)));
    found.ok_or_else(|| {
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
        "read_field" => {
            if args.get("field").is_none() {
                return Ok(Done::Told(show(draft)));
            }
            let spot = Spot::of(draft, args)?;
            let text = spot.text(draft);
            Ok(Done::Told(if text.is_empty() { format!("{} is empty.", spot.what) } else { text }))
        }
        "edit_field" => {
            let spot = Spot::of(draft, args)?;
            let text = quoted(&spot.what, &spot.text(draft), args, |words| holding(draft, words))?;
            Ok(Done::edit(&spot.what, spot.write(draft, &text), format!("{} changed.", spot.what)))
        }
        "write_field" => {
            let text = meant(args.needed("text")?);
            let greetings = draft.list("greetings");
            let another = args.number("number").is_none_or(|number| number == greetings.len() as i64 + 1);
            if field(args)?.0 == GREETING && another {
                return Ok(add_greeting(draft, &text, bench.edit));
            }
            let spot = Spot::of(draft, args)?;
            // Writing over words the model has never seen would undo somebody's work.
            if draft.get(&spot.place) != bench.seen.get(&spot.place) {
                return Err(format!(
                    "The user has just changed {}, so it wasn't written over. What they changed comes with this answer. \
                     Take it in, and write again if it is still needed.",
                    spot.what
                ));
            }
            Ok(Done::edit(&spot.what, spot.write(draft, &text), format!("{} written.", spot.what)))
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
        "read_example" => Ok(Done::Told(show(&reference(bench, args.needed("card")?, "example card")?.draft))),
        _ => Err(format!("{name} can't be used on a card.")),
    }
}

/// The field, or fields, that hold these words.
fn holding(draft: &Draft, words: &str) -> Option<String> {
    let fields = FIELDS.iter().filter(|(_, place, _)| draft.text(place).contains(words.trim()));
    let greetings = draft.list("greetings").into_iter().enumerate();
    let greetings = greetings.filter(|(_, id)| draft.text(&format!("greeting/{id}")).contains(words.trim()));
    let places = fields.map(|(name, ..)| (*name).to_owned()).chain(greetings.map(|(index, _)| called(index + 1)));
    Some(places.collect::<Vec<_>>().join(" and ")).filter(|places| !places.is_empty())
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
        let spot = Spot { what: name.into(), place: place.into() };
        match spot.text(draft) {
            text if text.is_empty() => empty.push(name),
            text => shown.push(format!("<field name=\"{name}\">\n{text}\n</field>")),
        }
    }
    if !empty.is_empty() {
        shown.push(format!("Empty: {}.", empty.join(", ")));
    }
    shown.join("\n")
}

/// What somebody else changed, a sentence or more for each.
pub(super) fn news(seen: &Draft, now: &Draft) -> Vec<String> {
    let mut news = Vec::new();
    for (name, place, _) in FIELDS.iter().filter(|(name, ..)| *name != GREETING) {
        let spot = Spot { what: (*name).into(), place: (*place).into() };
        let (before, after) = (spot.text(seen), spot.text(now));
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
    news
}
