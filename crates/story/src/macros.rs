//! `{{macros}}`: names, dice, variables and the time, filled into text.
//!
//! This runs once for each prompt and each message at the moment it is used, never as one pass
//! over a finished prompt. `{{random}}` has to roll again for each one, and a token count is only
//! right when it is taken after the names are in.

pub mod catalog;

use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::dice::Formula;
use crate::js;
use crate::random::Random;

/// Everything a macro can read out of the chat it is used in.
#[derive(Clone, Debug, Default)]
pub struct Environment {
    pub character: String,
    pub user: String,
    pub description: String,
    pub personality: String,
    pub scenario: String,
    pub persona: String,
    pub example_messages: String,
    pub character_version: String,
    pub character_prompt: String,
    pub character_post_history: String,
    pub creator_notes: String,
    pub model: String,
    pub last_message: String,
    pub last_user_message: String,
    pub last_character_message: String,
    pub max_context: Option<u64>,
    pub max_response: Option<u64>,
    /// Macros of one text, by lowercase name: `{{original}}` where a card overrides a prompt,
    /// `{{input}}` for a guided reply. They win over the built-in ones.
    pub extra: BTreeMap<String, Extra>,
}

/// What a macro of one text stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Extra {
    Always(String),
    /// Goes in the first time it is named, and is empty from then on.
    Once(String),
}

impl Environment {
    /// The same with one more macro.
    #[must_use]
    pub fn with(&self, name: &str, extra: Extra) -> Self {
        let mut environment = self.clone();
        environment.extra.insert(name.to_owned(), extra);
        environment
    }
}

/// The time as the clock on the wall shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Moment {
    pub year: i32,
    /// 1 to 12.
    pub month: u8,
    pub day: u8,
    /// 0 is Sunday.
    pub weekday: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

/// What a variable holds. SillyTavern's variables are numbers whenever they can be.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Variable {
    #[serde(serialize_with = "whole_numbers")]
    Number(f64),
    Text(String),
}

/// `3`, never `3.0`: these are saved with the chat.
#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde passes a reference")]
fn whole_numbers<S: serde::Serializer>(value: &f64, serializer: S) -> Result<S::Ok, S::Error> {
    if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_991.0 {
        serializer.serialize_i64(*value as i64)
    } else {
        serializer.serialize_f64(*value)
    }
}

pub type Variables = BTreeMap<String, Variable>;

/// Variables as they are saved. Anything that is neither text nor a number is left out.
pub fn read_variables(raw: &Value) -> Variables {
    let Some(raw) = raw.as_object() else { return Variables::new() };
    raw.iter().filter_map(|(name, value)| Some((name.clone(), serde_json::from_value(value.clone()).ok()?))).collect()
}

/// Variables, to be saved.
pub fn write_variables(variables: &Variables) -> Value {
    serde_json::to_value(variables).unwrap_or_default()
}

/// A macro nobody knew, and what it was in. It stays in the text, readable, and never stops a
/// message from being sent.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Warning {
    pub text: String,
    /// A prompt's name or a message's id.
    pub source: String,
}

/// What macros change as they run. Its owner decides whether any of it is kept: a request keeps
/// its variables, while drawing a greeting throws them away.
#[derive(Debug)]
pub struct Runtime {
    pub local: Variables,
    pub global: Variables,
    pub local_changed: bool,
    pub global_changed: bool,
    pub warnings: Vec<Warning>,
    seen: HashSet<(String, String)>,
    pub random: Random,
    pub now: Moment,
}

impl Runtime {
    pub fn new(local: Variables, global: Variables, now: Moment, random: Random) -> Self {
        Self {
            local,
            global,
            local_changed: false,
            global_changed: false,
            warnings: Vec::new(),
            seen: HashSet::new(),
            random,
            now,
        }
    }

    fn warn(&mut self, text: &str, source: &str) {
        if self.seen.insert((source.to_owned(), text.to_lowercase())) {
            self.warnings.push(Warning { text: text.to_owned(), source: source.to_owned() });
        }
    }

    fn variables(&mut self, global: bool) -> &mut Variables {
        if global { &mut self.global } else { &mut self.local }
    }

    fn set(&mut self, global: bool, name: &str, value: Variable) {
        self.variables(global).insert(name.to_owned(), value);
        *(if global { &mut self.global_changed } else { &mut self.local_changed }) = true;
    }

    /// Adds to a number, appends to text, and pushes onto a list written as JSON.
    fn add(&mut self, global: bool, name: &str, amount: &str) -> String {
        let current = self.variables(global).get(name).cloned().unwrap_or(Variable::Number(0.0));
        if let Variable::Text(text) = &current
            && let Ok(Value::Array(mut list)) = js::parse(text)
        {
            list.push(match Variable::read(amount) {
                Variable::Number(n) => serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number),
                Variable::Text(text) => Value::String(text),
            });
            let next = js::stringify(&list);
            self.set(global, name, Variable::Text(next.clone()));
            return next;
        }
        let next = match (current.number(), js::number(amount)) {
            (Some(a), Some(b)) => Variable::Number(a + b),
            _ => Variable::Text(format!("{current}{amount}")),
        };
        let shown = next.to_string();
        self.set(global, name, next);
        shown
    }
}

impl Variable {
    /// A number when the text is one.
    fn read(text: &str) -> Self {
        js::number(text).map_or_else(|| Self::Text(text.to_owned()), Self::Number)
    }

    fn number(&self) -> Option<f64> {
        match self {
            Self::Number(n) => n.is_finite().then_some(*n),
            Self::Text(text) => js::number(text),
        }
    }
}

impl std::fmt::Display for Variable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Number(n) => f.write_str(&js::number_to_string(*n)),
            Self::Text(text) => f.write_str(text),
        }
    }
}

/// Fills in the macros of `text`.
///
/// `seed` keeps `{{pick}}` on one answer: pass something of the chat's. `source` names the text in
/// a warning.
pub fn substitute(text: &str, environment: &Environment, seed: &str, runtime: &mut Runtime, source: &str) -> String {
    substitute_with(text, environment, seed, runtime, source, None)
}

/// [`substitute`], passing each value through `finish` before it goes in. Regex scripts escape a
/// name this way before it lands in a pattern. A macro nobody knew stays as it was written, and
/// isn't passed through: escaping it would turn text you can read into text you can't.
pub fn substitute_with(
    text: &str,
    environment: &Environment,
    seed: &str,
    runtime: &mut Runtime,
    source: &str,
    finish: Option<&dyn Fn(&str) -> String>,
) -> String {
    fill(text, environment, seed, runtime, source, finish, false)
}

/// The same for a text that may be `part_of_a_card` itself, and came out of another one.
fn fill(
    text: &str,
    environment: &Environment,
    seed: &str,
    runtime: &mut Runtime,
    source: &str,
    finish: Option<&dyn Fn(&str) -> String>,
    part_of_a_card: bool,
) -> String {
    let text = trim_macro(&legacy_names(text, environment)).into_owned();
    if !text.contains("{{") {
        return text;
    }

    let mut out = String::with_capacity(text.len());
    let mut pass = Pass { part_of_a_card, ..Pass::default() };
    let mut rest = text.as_str();
    while let Some((before, body, after)) = next_macro(rest) {
        out.push_str(before);
        let whole = &rest[before.len()..rest.len() - after.len()];
        match resolve(whole, body, environment, seed, runtime, source, &mut pass) {
            Some(value) => match finish {
                Some(finish) => out.push_str(&finish(&value)),
                None => out.push_str(&value),
            },
            None => out.push_str(whole),
        }
        rest = after;
    }
    out.push_str(rest);

    // Anything still shaped like a macro came out of a value. It is told about, not touched.
    // Angle brackets aren't: the five old ones are done above, and `<RULES>` and friends are the
    // section headings presets are full of.
    let mut left = out.as_str();
    while let Some((before, _, after)) = next_macro(left) {
        runtime.warn(&left[before.len()..left.len() - after.len()], source);
        left = after;
    }
    out
}

/// The first `{{…}}` with no brace inside it: what comes before, its body, and what comes after.
pub(crate) fn next_macro(text: &str) -> Option<(&str, &str, &str)> {
    let mut from = 0;
    loop {
        let open = from + text[from..].find("{{")?;
        let body = &text[open + 2..];
        let end = body.find(['{', '}'])?;
        if body[end..].starts_with("}}") {
            return Some((&text[..open], &body[..end], &body[end + 2..]));
        }
        // `{{{char}}}` is a macro one brace further along.
        from = open + 1;
    }
}

/// SillyTavern's old names, `<USER>` and the rest, which older cards still use.
fn legacy_names<'t>(text: &'t str, environment: &Environment) -> Cow<'t, str> {
    if !text.contains('<') {
        return Cow::Borrowed(text);
    }
    let mut out = String::new();
    let mut kept = 0;
    for (at, _) in text.match_indices('<') {
        let Some(name) = ["USER", "BOT", "CHARIFNOTGROUP", "CHAR", "GROUP"].into_iter().find(|name| {
            let end = at + 1 + name.len();
            text.get(at + 1..end).is_some_and(|word| word.eq_ignore_ascii_case(name)) && text[end..].starts_with('>')
        }) else {
            continue;
        };
        out.push_str(&text[kept..at]);
        out.push_str(if name == "USER" { &environment.user } else { &environment.character });
        kept = at + name.len() + 2;
    }
    if kept == 0 {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[kept..]);
    Cow::Owned(out)
}

/// `{{trim}}` takes the space around itself away, and goes before anything else is filled in.
fn trim_macro(text: &str) -> Cow<'_, str> {
    const TRIM: &str = "{{trim}}";
    let mut out = String::new();
    let mut kept = 0;
    let mut from = 0;
    while let Some(at) = text[from..].find("{{").map(|at| from + at) {
        if !text.get(at..at + TRIM.len()).is_some_and(|word| word.eq_ignore_ascii_case(TRIM)) {
            from = at + 1;
            continue;
        }
        out.push_str(js::trim_end(&text[kept..at]));
        let after = at + TRIM.len();
        kept = text.len() - js::trim_start(&text[after..]).len();
        from = kept;
    }
    if from == 0 || (out.is_empty() && kept == 0) {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[kept..]);
    Cow::Owned(out)
}

/// What has to be remembered from one macro of a text to the next.
#[derive(Default)]
struct Pass {
    /// `{{pick}}`s so far. Two that are written alike still choose for themselves.
    picks: u32,
    used: HashSet<String>,
    /// The text is out of a card. Another of its texts isn't put into it, or two that name each
    /// other would never end.
    part_of_a_card: bool,
}

/// One macro, or `None` when nobody knows it.
fn resolve(
    whole: &str,
    body: &str,
    environment: &Environment,
    seed: &str,
    runtime: &mut Runtime,
    source: &str,
    pass: &mut Pass,
) -> Option<String> {
    let raw = js::trim(body);
    if raw.is_empty() {
        return None;
    }
    // A comment.
    if raw.starts_with("//") {
        return Some(String::new());
    }

    let end = raw.find(|c| c == ':' || js::is_space(c)).unwrap_or(raw.len());
    let name = raw[..end].to_lowercase();
    // Only the separator goes: `{{setvar::a}}` and `{{setvar a}}` both name the variable `a`.
    let arguments = raw[end..].strip_prefix("::").or_else(|| raw[end..].strip_prefix(':')).unwrap_or(&raw[end..]);
    let arguments = js::trim(arguments);
    let global = name.contains("global");

    Some(match name.as_str() {
        "roll" => Formula::parse(arguments)
            .map_or_else(String::new, |formula| formula.roll(&mut runtime.random).total.to_string()),
        "random" => {
            let choices = choices(arguments);
            runtime.random.index(choices.len()).map_or_else(String::new, |i| choices[i].to_owned())
        }
        "pick" => {
            let choices = choices(arguments);
            if choices.is_empty() {
                return Some(String::new());
            }
            let key = format!("{seed}:{raw}:{}", pass.picks);
            pass.picks += 1;
            choices[js::hash(&key) as usize % choices.len()].to_owned()
        }
        // By character, where 3.x went by UTF-16 unit and broke every emoji in half.
        "reverse" => arguments.chars().rev().collect(),

        "setvar" | "setglobalvar" | "addvar" | "addglobalvar" => {
            let (variable, value) = pair(arguments);
            if variable.is_empty() {
                runtime.warn(whole, source);
                return None;
            }
            if name.starts_with("set") {
                runtime.set(global, variable, Variable::read(value));
            } else {
                runtime.add(global, variable, value);
            }
            String::new()
        }
        "incvar" | "incglobalvar" | "decvar" | "decglobalvar" => {
            if arguments.is_empty() {
                runtime.warn(whole, source);
                return None;
            }
            runtime.add(global, arguments, if name.starts_with("inc") { "1" } else { "-1" })
        }
        "getvar" | "getglobalvar" => {
            runtime.variables(global).get(arguments).map_or_else(String::new, ToString::to_string)
        }
        "hasvar" | "varexists" | "hasglobalvar" | "globalvarexists" => {
            runtime.variables(global).contains_key(arguments).to_string()
        }
        "deletevar" | "flushvar" | "deleteglobalvar" | "flushglobalvar" => {
            if runtime.variables(global).remove(arguments).is_some() {
                *(if global { &mut runtime.global_changed } else { &mut runtime.local_changed }) = true;
            }
            String::new()
        }

        _ => match environment.extra.get(&name) {
            Some(Extra::Always(text)) => text.clone(),
            Some(Extra::Once(text)) => {
                if pass.used.insert(name) {
                    text.clone()
                } else {
                    String::new()
                }
            }
            None => match value(&name, environment, runtime.now) {
                Some(_) if pass.part_of_a_card && WRITTEN.contains(&&*name) => {
                    runtime.warn(whole, source);
                    return None;
                }
                Some(text) if WRITTEN.contains(&&*name) => fill(&text, environment, seed, runtime, source, None, true),
                Some(value) => value,
                None => {
                    runtime.warn(whole, source);
                    return None;
                }
            },
        },
    })
}

/// The macros that only read something out. [`VALUES`] lists their names, and a test holds the two
/// together, so the macro reference can't fall behind.
fn value(name: &str, e: &Environment, now: Moment) -> Option<String> {
    let number = |n: Option<u64>| n.map_or_else(String::new, |n| n.to_string());
    Some(match name {
        // There are no group chats, so SillyTavern's names for a group mean the character.
        "char" | "bot" | "group" | "charifnotgroup" => e.character.clone(),
        "user" => e.user.clone(),
        "description" => e.description.clone(),
        "personality" => e.personality.clone(),
        "scenario" => e.scenario.clone(),
        "persona" => e.persona.clone(),
        "mesexamples" | "mesexamplesraw" => e.example_messages.clone(),
        "charversion" | "char_version" => e.character_version.clone(),
        "charprompt" => e.character_prompt.clone(),
        "charjailbreak" | "charinstruction" => e.character_post_history.clone(),
        "creatornotes" => e.creator_notes.clone(),
        "model" => e.model.clone(),
        "lastmessage" | "lastchatmessage" => e.last_message.clone(),
        "lastusermessage" => e.last_user_message.clone(),
        "lastcharmessage" => e.last_character_message.clone(),
        "maxcontext" | "maxcontexttokens" => number(e.max_context),
        "maxresponse" | "maxresponsetokens" => number(e.max_response),
        "maxprompt" | "maxprompttokens" => {
            e.max_context.unwrap_or(0).saturating_sub(e.max_response.unwrap_or(0)).to_string()
        }
        "time" => {
            let hour = if now.hour.is_multiple_of(12) { 12 } else { now.hour % 12 };
            format!("{hour}:{:02} {}", now.minute, if now.hour >= 12 { "PM" } else { "AM" })
        }
        "date" => format!("{} {}, {}", MONTHS[usize::from(now.month.clamp(1, 12)) - 1], now.day, now.year),
        "weekday" => WEEKDAYS[usize::from(now.weekday % 7)].into(),
        "isotime" => format!("{:02}:{:02}:{:02}", now.hour, now.minute, now.second),
        "isodate" => format!("{}-{:02}-{:02}", now.year, now.month, now.day),
        "newline" => "\n".into(),
        "noop" => String::new(),
        _ => return None,
    })
}

/// Those of [`VALUES`] that somebody wrote macros into, as cards and personas are full of them.
/// They are filled in on the way, as in SillyTavern. A name or a message never is.
const WRITTEN: &[&str] = &[
    "description",
    "personality",
    "scenario",
    "persona",
    "mesexamples",
    "mesexamplesraw",
    "charprompt",
    "charjailbreak",
    "charinstruction",
    "creatornotes",
];

/// Every macro that reads something out.
pub const VALUES: &[&str] = &[
    "char",
    "bot",
    "user",
    "group",
    "charifnotgroup",
    "description",
    "personality",
    "scenario",
    "persona",
    "mesexamples",
    "mesexamplesraw",
    "charversion",
    "char_version",
    "charprompt",
    "charjailbreak",
    "charinstruction",
    "creatornotes",
    "model",
    "lastmessage",
    "lastchatmessage",
    "lastusermessage",
    "lastcharmessage",
    "maxcontext",
    "maxcontexttokens",
    "maxresponse",
    "maxresponsetokens",
    "maxprompt",
    "maxprompttokens",
    "time",
    "date",
    "weekday",
    "isotime",
    "isodate",
    "newline",
    "noop",
];

/// Every macro that takes something and does something with it.
pub const ACTIONS: &[&str] = &[
    "roll",
    "random",
    "pick",
    "reverse",
    "setvar",
    "setglobalvar",
    "addvar",
    "addglobalvar",
    "incvar",
    "incglobalvar",
    "decvar",
    "decglobalvar",
    "getvar",
    "getglobalvar",
    "hasvar",
    "varexists",
    "hasglobalvar",
    "globalvarexists",
    "deletevar",
    "flushvar",
    "deleteglobalvar",
    "flushglobalvar",
];

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// `a::b::c`, or `a,b,c` when there is no `::` in it.
fn choices(arguments: &str) -> Vec<&str> {
    let separator = if arguments.contains("::") { "::" } else { "," };
    arguments.split(separator).map(js::trim).filter(|choice| !choice.is_empty()).collect()
}

/// `name::value`, or `name value` when there is no `::` in it.
fn pair(arguments: &str) -> (&str, &str) {
    let (name, value) =
        arguments.split_once("::").or_else(|| arguments.split_once(js::is_space)).unwrap_or((arguments, ""));
    (js::trim(name), js::trim(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOON: Moment = Moment { year: 2026, month: 12, day: 5, weekday: 6, hour: 12, minute: 4, second: 9 };

    fn runtime() -> Runtime {
        Runtime::new(Variables::new(), Variables::new(), NOON, Random::seeded(1))
    }

    fn environment() -> Environment {
        Environment {
            character: "Mira".into(),
            user: "Sam".into(),
            max_context: Some(8000),
            max_response: Some(500),
            extra: BTreeMap::from([("original".into(), Extra::Once("the original".into()))]),
            ..Environment::default()
        }
    }

    fn fill(text: &str) -> String {
        substitute(text, &environment(), "seed", &mut runtime(), "test")
    }

    #[test]
    fn names_and_values() {
        assert_eq!(fill("{{char}} and {{ User }}, {{BOT}}"), "Mira and Sam, Mira");
        assert_eq!(fill("<USER>, <bot>, <CharIfNotGroup>, <RULES>, <user"), "Sam, Mira, Mira, <RULES>, <user");
        assert_eq!(fill("{{{char}}}"), "{Mira}");
        assert_eq!(fill("{{original}}{{// a note }}{{noop}}!"), "the original!");
        assert_eq!(fill("{{maxPrompt}} {{maxContext}}"), "7500 8000");
        assert_eq!(
            fill("{{time}} | {{date}} | {{weekday}} | {{isotime}} | {{isodate}}"),
            "12:04 PM | December 5, 2026 | Saturday | 12:04:09 | 2026-12-05"
        );
        assert_eq!(fill("a{{newline}}b"), "a\nb");
    }

    #[test]
    fn trim_takes_the_space_around_it() {
        assert_eq!(fill("one \n\n {{trim}} \n two"), "onetwo");
        assert_eq!(fill("{{TRIM}}  start, {{trim}} {{trim}} end  {{trim}}"), "start,end");
        assert_eq!(fill("nothing to {{char}}"), "nothing to Mira");
    }

    #[test]
    fn an_unknown_macro_stays_readable_and_is_reported_once() {
        let mut runtime = runtime();
        let text = substitute("{{nope}} {{NOPE}} {{}} {{char}}", &environment(), "", &mut runtime, "main");
        assert_eq!(text, "{{nope}} {{NOPE}} {{}} Mira");
        assert_eq!(runtime.warnings.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["{{nope}}", "{{}}"]);
        assert!(runtime.warnings.iter().all(|w| w.source == "main"));
    }

    #[test]
    fn what_a_card_says_is_filled_in_where_it_goes() {
        let environment = Environment {
            scenario: "{{user}} waits for {{char}}. {{setvar::late::yes}}{{personality}}".into(),
            personality: "Dry, says {{scenario}}".into(),
            ..environment()
        };
        let mut runtime = runtime();
        let text = substitute("[Where: {{scenario}}] {{getvar::late}}", &environment, "", &mut runtime, "scenario");
        // One text of a card isn't put into another, or these two would never end.
        assert_eq!(text, "[Where: Sam waits for Mira. {{personality}}] yes");
        assert_eq!(runtime.warnings.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["{{personality}}"]);
    }

    #[test]
    fn a_value_is_never_filled_in_again() {
        let environment = Environment { character: "{{user}}".into(), user: "Sam".into(), ..Environment::default() };
        let mut runtime = runtime();
        assert_eq!(substitute("{{char}}", &environment, "", &mut runtime, "x"), "{{user}}");
        assert_eq!(runtime.warnings.len(), 1);
    }

    #[test]
    fn variables() {
        let mut r = runtime();
        let mut fill = |text: &str| substitute(text, &environment(), "", &mut r, "x");
        assert_eq!(fill("{{setvar::gold::5}}{{addvar::gold::2.5}}{{getvar::gold}}"), "7.5");
        assert_eq!(fill("{{incvar::gold}} {{decvar gold}} {{hasvar::gold}} {{hasvar::silver}}"), "8.5 7.5 true false");
        assert_eq!(fill("{{setvar name Ann Lee}}{{addvar::name::!}}{{getvar::name}}"), "Ann Lee!");
        assert_eq!(
            fill("{{setvar::list::[1]}}{{addvar::list::two}}{{addvar::list::3}}{{getvar::list}}"),
            r#"[1,"two",3]"#
        );
        assert_eq!(
            fill("{{setglobalvar::x::1}}{{getvar::x}}{{getglobalvar::x}}{{flushglobalvar::x}}{{getglobalvar::x}}"),
            "1"
        );
        assert_eq!(fill("{{setvar::}}"), "{{setvar::}}");
        assert!(r.local_changed && r.global_changed);
        assert_eq!(r.local["gold"], Variable::Number(7.5));
        assert_eq!(serde_json::to_string(&Variable::Number(3.0)).unwrap(), "3");
    }

    #[test]
    fn reading_changes_nothing() {
        let mut r = runtime();
        substitute("{{getvar::x}}{{hasvar::x}}{{deletevar::x}}", &environment(), "", &mut r, "x");
        assert!(!r.local_changed && !r.global_changed);
    }

    #[test]
    fn chance() {
        let mut r = runtime();
        let mut seen = HashSet::new();
        for _ in 0..200 {
            seen.insert(substitute("{{random::a::b , c::d}}", &environment(), "", &mut r, "x"));
        }
        assert_eq!(seen, HashSet::from(["a", "b , c", "d"].map(String::from)));
        assert_eq!(fill("{{random}}{{pick:}}{{roll:nonsense}}"), "");

        // A pick stays put for a seed, and two in one text needn't agree.
        assert_eq!(fill("{{pick::a::b::c}}"), fill("{{pick::a::b::c}}"));
        assert!((1..=6).contains(&fill("{{roll:6}}").parse::<i32>().unwrap()));
    }

    #[test]
    fn values_go_through_the_finisher_and_unknown_macros_do_not() {
        let shout = |text: &str| text.to_uppercase();
        assert_eq!(
            substitute_with("{{char}} {{nope}} plain", &environment(), "", &mut runtime(), "x", Some(&shout)),
            "MIRA {{nope}} plain"
        );
    }

    #[test]
    fn the_lists_of_names_are_the_ones_that_work() {
        for name in VALUES {
            assert!(value(name, &environment(), NOON).is_some(), "{name}");
        }
        for name in ACTIONS {
            let mut r = runtime();
            substitute(&format!("{{{{{name}::a::b}}}}"), &environment(), "", &mut r, "x");
            assert!(r.warnings.is_empty(), "{name}");
        }
    }
}
