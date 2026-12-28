//! What both Co-Creators' tools have in common: making out what a model asks for, changing a text
//! it quotes from, and telling it what went wrong in a way that its next try gets right.

use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use wackchatter_story::draft::{Change, Draft, is_order};
use wackchatter_story::js;
use wackchatter_story::passage::{self, Miss};
use wackcore::ToolDef;
use wackcore::agent::coerced;

use super::{Kind, card, preset};

/// What a tool has to work with.
#[derive(Clone, Copy)]
pub(super) struct Bench<'a> {
    pub draft: &'a Draft,
    /// The draft as the model was last told of it.
    pub seen: &'a Draft,
    pub references: &'a [Reference],
    /// The number the edit will have, if this makes one.
    pub edit: u32,
    pub today: Date,
    /// The call is still being written, so what it leaves out may come yet.
    pub half: bool,
}

/// An example card, or a preset kept to learn from. It can be read and never changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Reference {
    pub name: String,
    pub draft: Draft,
}

/// Something to try a preset on. It runs when the person says so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Test {
    pub message: String,
    /// Whether to begin the test chat again first.
    pub restart: bool,
    pub why: String,
}

/// What came of a call. The error is for the model, which gets to try again.
pub(super) type Outcome = Result<Done, String>;

#[derive(Debug)]
pub(super) enum Done {
    /// Something for the model to read.
    Told(String),
    Edit {
        /// What was changed, in a few words: `description`, `the new block "Style"`.
        what: String,
        changes: Vec<Change>,
        /// What the model is told of it.
        told: String,
    },
    Test(Test),
}

impl Done {
    /// An edit that `told` sums up. Without a change it is none, and [`run`] says so.
    pub fn edit(what: impl Into<String>, changes: impl IntoIterator<Item = Change>, told: impl Into<String>) -> Self {
        Self::Edit { what: what.into(), changes: changes.into_iter().collect(), told: told.into() }
    }
}

/// Does what a model asked for, without changing anything itself.
pub(super) fn run(kind: Kind, name: &str, input: &Value, bench: &Bench<'_>) -> Outcome {
    let tools = kind.tools();
    // Some models put the name of a namespace in front.
    let named = tools.iter().find(|tool| tool.name == name);
    let Some(tool) = named.or_else(|| tools.iter().find(|tool| plain(name).ends_with(&plain(&tool.name)))) else {
        let names: Vec<&str> = tools.iter().map(|tool| &*tool.name).collect();
        return Err(format!("There is no tool called {name}. There are {}.", names.join(", ")));
    };
    let args = Args::read(input, &tool.input_schema)?;
    let outcome = match kind {
        Kind::Card => card::run(&tool.name, &args, bench),
        Kind::Preset => preset::run(&tool.name, &args, bench),
    };
    let stray = args.stray(tool).map(|stray| format!(" {stray}")).unwrap_or_default();
    match outcome.map_err(|why| why + &stray)? {
        Done::Edit { what, changes, .. } if is_late(tool, &changes, bench) => Err(format!(
            "The user has just changed something there, so this wasn't done: {what}. What they changed comes with this \
             answer. Take it in, and make the call again if it is still needed."
        )),
        Done::Edit { changes, .. } if changes.is_empty() => match &*stray {
            "" => Ok(Done::Told("It is like that already, so nothing was changed.".into())),
            stray => Err(format!("Nothing was changed.{stray}")),
        },
        Done::Edit { what, changes, told } => Ok(Done::Edit { what, changes, told: told + &stray }),
        done => Ok(done),
    }
}

/// Whether these changes would undo what somebody did since the model last looked. Words it quotes are
/// found in what stands there now, and a list only gets or loses the thing that is meant.
fn is_late(tool: &ToolDef, changes: &[Change], bench: &Bench<'_>) -> bool {
    let is_news = |place: &str| !is_order(place) && bench.draft.get(place) != bench.seen.get(place);
    !tool.name.starts_with("edit_") && changes.iter().any(|change| is_news(&change.place))
}

pub(super) fn tool(name: &str, about: &str, properties: Value, required: &[&str]) -> ToolDef {
    ToolDef::new(name, about, json!({ "type": "object", "properties": properties, "required": required }))
}

/// What a model filled in, by our names for it.
#[derive(Clone)]
pub(super) struct Args {
    given: Map<String, Value>,
    /// What it gave under names that mean nothing here.
    stray: Vec<String>,
    /// Whether it called a new name just a name.
    says_name: bool,
}

/// Models that learnt on other apps' tools use their names for things now and then, and those of
/// SillyTavern's files. The first that is there is the one that is meant.
const OTHER_NAMES: [(&str, &[&str]); 19] = [
    ("old_text", &["old_string", "old_str", "old", "find", "search"]),
    ("new_text", &["new_string", "new_str", "new", "replace", "replacement"]),
    ("text", &["content", "new_text", "new_content", "value"]),
    ("everywhere", &["replace_all", "all"]),
    ("field", &["name", "slot"]),
    ("number", &["index"]),
    ("label", &["title", "version", "date", "name"]),
    ("entry", &["name", "title", "comment", "lorebook_entry"]),
    ("keys", &["key", "keywords", "triggers"]),
    ("always", &["constant"]),
    ("block", &["identifier", "id", "name"]),
    ("new_name", &["name"]),
    ("depth", &["injection_depth"]),
    ("order", &["injection_order"]),
    ("only", &["injection_trigger"]),
    ("final", &["forbid_overrides"]),
    ("setting", &["key", "name"]),
    ("value", &["new_value", "text", "content"]),
    ("on", &["enabled"]),
];

/// Asked for one change, some models send a list of them.
const SEVERAL: &str = "edits";

/// What else models call this argument.
pub(super) fn other_names(name: &str) -> &'static [&'static str] {
    OTHER_NAMES.iter().find(|(ours, _)| *ours == name).map_or(&[], |(_, others)| others)
}

impl Args {
    fn read(input: &Value, schema: &Value) -> Result<Self, String> {
        let Value::Object(said) = coerced(input, schema) else {
            return Err(
                "The arguments couldn't be read as JSON, so nothing was done. Make the call again, with every \
                        quotation mark and line break inside a text escaped."
                    .into(),
            );
        };
        let ours = || schema["properties"].as_object().into_iter().flatten();
        let mut args = Self::of(said, &ours().map(|(name, _)| &**name).collect::<Vec<_>>());
        // What came under another name hasn't been read as what it is yet.
        if let Value::Object(given) = coerced(&Value::Object(std::mem::take(&mut args.given)), schema) {
            args.given = given;
        }
        for (name, property) in ours() {
            let Some(value) = args.given.get(name) else { continue };
            let has_to_be = match property["type"].as_str() {
                Some("string") if !value.is_string() => "a text",
                Some("array") if !value.is_array() => "a list",
                // Nothing in the place of one of these is nothing said about it.
                Some("integer" | "boolean") if value == "" => {
                    args.given.shift_remove(name);
                    continue;
                }
                Some("integer") if whole(value).is_none() => "a whole number",
                Some("boolean") if switch(value).is_none() => "true or false",
                _ => continue,
            };
            return Err(format!("“{name}” has to be {has_to_be}, so nothing was done."));
        }
        Ok(args)
    }

    /// Everything that was `said` under the one of `names` it is meant for. Nothing is meant for two of
    /// them, and what has a name of ours goes before what only may be meant.
    fn of(mut said: Map<String, Value>, names: &[&str]) -> Self {
        said.retain(|_, value| !value.is_null());
        let (mut given, mut says_name) = (Map::new(), false);
        let mut take = |name: &str, called: &str| {
            let key = said.keys().find(|key| plain(key) == plain(called)).filter(|_| !given.contains_key(name));
            let Some(value) = key.cloned().and_then(|key| said.shift_remove(&key)) else { return false };
            given.insert(name.to_owned(), value);
            true
        };
        for name in names {
            take(name, name);
        }
        for name in names {
            let other = other_names(name).iter().any(|other| take(name, other));
            says_name |= other && *name == "new_name";
        }
        if names.contains(&"old_text") {
            take(SEVERAL, SEVERAL);
        }
        Self { given, stray: said.into_iter().map(|(key, _)| key).collect(), says_name }
    }

    /// What to say of the arguments that `tool` has no use for. A model that isn't told believes that
    /// they did something.
    fn stray(&self, tool: &ToolDef) -> Option<String> {
        let (are, it) = match self.stray.len() {
            0 => return None,
            1 => ("is no argument", "it"),
            _ => ("are no arguments", "them"),
        };
        let stray: Vec<String> = self.stray.iter().map(|name| format!("“{name}”")).collect();
        let takes = tool.input_schema["properties"].as_object().into_iter().flatten().map(|(name, _)| &**name);
        Some(format!(
            "{} {are} of {}, so nothing came of {it}. It takes {}.",
            listed(stray.iter().map(|name| &**name)),
            tool.name,
            listed(takes)
        ))
    }

    /// Whether it says anything but `name`.
    pub fn says_more_than(&self, name: &str) -> bool {
        self.given.keys().any(|given| given != name)
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.given.get(name)
    }

    pub fn text(&self, name: &str) -> Option<&str> {
        self.get(name)?.as_str()
    }

    pub fn needed(&self, name: &str) -> Result<&str, String> {
        self.text(name).ok_or_else(|| left_out(name))
    }

    /// Another name for what is called `now`. Where a model only says “name”, it may say again which one it
    /// means, and writes that a little differently.
    pub fn new_name(&self, now: &str) -> Option<&str> {
        let name = self.text("new_name")?.trim();
        let again = self.says_name && plain(name) == plain(now);
        (!name.is_empty() && name != now && !again).then_some(name)
    }

    pub fn number(&self, name: &str) -> Option<i64> {
        whole(self.get(name)?)
    }

    pub fn flag(&self, name: &str) -> Option<bool> {
        switch(self.get(name)?)
    }
}

fn whole(value: &Value) -> Option<i64> {
    js::to_number(value).filter(|number| number.fract() == 0.0).map(|number| number as i64)
}

pub(super) fn left_out(name: &str) -> String {
    format!("The argument “{name}” was left out, so nothing was done. Make the call again with it.")
}

/// `true` and `false`, and the words for them.
pub(super) fn switch(value: &Value) -> Option<bool> {
    match value.as_str().map(|word| word.trim().to_lowercase()).as_deref() {
        None => value.as_bool(),
        Some("true" | "on" | "yes") => Some(true),
        Some("false" | "off" | "no") => Some(false),
        Some(_) => None,
    }
}

/// Several things in one sentence: `a, b and c`.
pub(super) fn listed<'a>(things: impl Iterator<Item = &'a str>) -> String {
    let things: Vec<&str> = things.collect();
    match &things[..] {
        [several @ .., last] if !several.is_empty() => format!("{} and {last}", several.join(", ")),
        few => few.concat(),
    }
}

/// A name without what people and models write differently in one.
pub(super) fn plain(name: &str) -> String {
    name.chars().filter(|letter| letter.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// A text as it was meant. Now and then a model escapes its line breaks twice, and they would
/// stand in the card as `\n`.
pub(super) fn meant(text: &str) -> String {
    if text.contains("\\n\\n") && !text.contains('\n') { unescaped(text) } else { text.replace("\r\n", "\n") }
}

fn unescaped(text: &str) -> String {
    text.replace("\\n", "\n").replace("\\\"", "\"")
}

/// A text the model can change.
pub(super) struct Text {
    /// What it is called.
    pub what: String,
    /// Where it is in the draft.
    pub place: String,
    pub says: String,
}

/// Where a model's words may be when it doesn't say.
pub(super) struct Among {
    /// All of it, in a word or two.
    pub whole: &'static str,
    /// The argument that says which text of it is meant.
    pub which: &'static str,
    pub texts: Vec<Text>,
}

/// The texts that change where the model quoted them, and what they say then. It names the one it
/// means, or leaves finding the words to the app: in the only text that says them, or in all that
/// do with `everywhere`.
pub(super) fn edited(among: Among, named: Option<Text>, args: &Args) -> Result<Vec<(Text, String)>, String> {
    let Among { whole, which, texts } = among;
    let everywhere = args.flag("everywhere").unwrap_or_default();
    let names = |texts: &[Text]| listed(texts.iter().map(|text| &*text.what));
    let new = args.text("new_text").unwrap_or_default();
    let saying = |texts: Vec<Text>, words: &str| -> Vec<Text> {
        texts.into_iter().filter(|text| passage::says(&text.says, words, new, everywhere)).collect()
    };
    if let Some(text) = named {
        let others = names(&saying(texts, args.text("old_text").unwrap_or_default()));
        let says = changed(&text, args, everywhere, &others)?;
        return Ok(vec![(text, says)]);
    }
    if args.get(SEVERAL).is_some() {
        return Err(format!("Say which {which} to change."));
    }
    let words = args.needed("old_text")?;
    let near = texts.iter().rev().filter_map(|text| Some((passage::alike(&text.says, words)?, text.what.clone())));
    let near = near.max_by_key(|((words, _), _)| *words);
    let found = saying(texts, words);
    let names = names(&found);
    match (&found[..], near) {
        ([], Some(((_, passage), what))) => {
            return Err(format!(
                "These words aren't in {whole}, so nothing was changed. The nearest passage is in {what}:\n<text>\n{passage}\n</text>"
            ));
        }
        ([], None) => return Err(format!("Nothing like these words is in {whole}, so nothing was changed.")),
        ([_, _, ..], _) if !everywhere => {
            return Err(format!(
                "These words are in {names}, so nothing was changed. Say which {which}, or set everywhere to true to \
                 change them all."
            ));
        }
        _ => {}
    }
    let edited = found.into_iter().map(|text| changed(&text, args, everywhere, "").map(|says| (text, says)));
    edited.collect()
}

/// What `text` says with its quoted words changed. `others` say them too.
fn changed(text: &Text, args: &Args, everywhere: bool, others: &str) -> Result<String, String> {
    let what = &text.what;
    let several = args.get(SEVERAL).and_then(Value::as_array);
    let each: Vec<Args> = match several {
        Some(edits) => {
            let edits = edits.iter().filter_map(Value::as_object).cloned();
            edits.map(|edit| Args::of(edit, &["old_text", "new_text"])).collect()
        }
        None => vec![args.clone()],
    };
    let mut now = text.says.clone();
    for edit in &each {
        let (old, new) = (edit.needed("old_text")?, edit.needed("new_text")?);
        if now.trim().is_empty() && old.trim().is_empty() {
            now = meant(new);
            continue;
        }
        if text.says.trim().is_empty() {
            return Err(format!("{what} is empty, so there is nothing in it to change. Write it instead."));
        }
        let mut done = passage::replace(&now, old, &meant(new), everywhere);
        if matches!(done, Err(Miss::Absent(_))) && old.contains("\\n") {
            done = passage::replace(&now, &unescaped(old), &unescaped(new), everywhere).or(done);
        }
        now = done.map_err(|miss| match miss {
            Miss::Nothing => format!("old_text is empty. Quote the words in {what} that should change."),
            Miss::Same => format!("{what} says that already, so nothing was changed."),
            Miss::Several(times) => format!(
                "These words are in {what} {times} times, so nothing was changed. Quote a little more to say which, \
                 or set everywhere to true to change them all."
            ),
            Miss::Absent(_) if !others.is_empty() => {
                format!("These words aren't in {what}, so nothing was changed. They are in {others}.")
            }
            Miss::Absent(Some(nearest)) => format!(
                "These words aren't in {what}, so nothing was changed. The nearest passage there is:\n<text>\n{nearest}\n</text>"
            ),
            Miss::Absent(None) => {
                format!("Nothing like these words is in {what}, so nothing was changed. Read it again.")
            }
        })?;
    }
    Ok(now)
}

/// A text somebody else changed, told as briefly as it can be.
pub(super) fn news(what: &str, before: &str, after: &str) -> String {
    if after.trim().is_empty() {
        return format!("The user emptied {what}.");
    }
    let changes = passage::changes(before, after);
    let told: usize = changes.iter().map(|(was, is)| was.len() + is.len()).sum();
    if before.trim().is_empty() || told > after.len() {
        return format!("The user wrote {what}. It says now:\n<text>\n{after}\n</text>");
    }
    let mut news = format!("The user changed {what}.");
    for (was, is) in changes {
        let (was, is) = (was.trim(), is.trim());
        news.push_str(&match is {
            "" => format!("\nTaken out: {was}"),
            _ => format!("\nWas: {was}\nNow: {is}"),
        });
    }
    if passage::changes(before, after).is_empty() {
        news.push_str(" Only the space between its words is different.");
    }
    news
}

/// How a text begins, to tell it from others.
pub(super) fn beginning(text: &str) -> String {
    let line = text.trim().lines().next().unwrap_or_default();
    let short: String = line.chars().take(48).collect();
    if short.len() < text.trim().len() { format!("“{}…”", short.trim_end()) } else { format!("“{short}”") }
}

/// The reference a model asked for by name.
pub(super) fn reference<'a>(bench: &Bench<'a>, asked: &str, kind: &str) -> Result<&'a Reference, String> {
    let exact = bench.references.iter().find(|reference| reference.name == asked);
    if let Some(found) = exact.or_else(|| bench.references.iter().find(|each| plain(&each.name) == plain(asked))) {
        return Ok(found);
    }
    let names: Vec<String> = bench.references.iter().map(|reference| format!("“{}”", reference.name)).collect();
    Err(match &names[..] {
        [] => format!("There are no {kind}s."),
        names => format!("There is no {kind} called “{asked}”. There are {}.", names.join(", ")),
    })
}
