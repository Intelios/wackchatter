//! What the macros are called and what each does, for whoever writes one.

use std::ops::Range;

use crate::js;

/// What a macro is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Names,
    Randomness,
    Variables,
    Card,
    Chat,
    Time,
    Generation,
    Utility,
}

impl Group {
    pub fn name(self) -> &'static str {
        match self {
            Self::Names => "Names",
            Self::Randomness => "Randomness",
            Self::Variables => "Variables",
            Self::Card => "Character card",
            Self::Chat => "This chat",
            Self::Time => "Time",
            Self::Generation => "Generation",
            Self::Utility => "Utility",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: &'static str,
    /// What else it answers to. These are never suggested.
    pub also: &'static [&'static str],
    pub group: Group,
    /// How it is written, with an example of whatever it takes.
    pub usage: &'static str,
    pub about: &'static str,
}

const fn entry(
    name: &'static str,
    also: &'static [&'static str],
    group: Group,
    usage: &'static str,
    about: &'static str,
) -> Entry {
    Entry { name, also, group, usage, about }
}

use Group::{Card, Chat, Generation, Names, Randomness, Time, Utility, Variables};

#[rustfmt::skip]
pub const CATALOG: &[Entry] = &[
    entry("char", &["bot", "group", "charifnotgroup"], Names, "{{char}}", "The character's name."),
    entry("user", &[], Names, "{{user}}", "Your name — the persona you are writing as."),
    entry("roll", &[], Randomness, "{{roll::1d20}}", "Roll dice. Accepts 2d6, 3d6+4, d20, or a bare number for one die."),
    entry("random", &[], Randomness, "{{random::heads::tails}}", "One of the choices, drawn afresh every time the text is resolved."),
    entry("pick", &[], Randomness, "{{pick::north::south::east}}", "Like random, but the choice sticks for this chat instead of re-rolling."),
    entry("setvar", &[], Variables, "{{setvar::name::value}}", "Store a value in this chat. Resolves to nothing."),
    entry("getvar", &[], Variables, "{{getvar::name}}", "Read a value stored in this chat."),
    entry("addvar", &[], Variables, "{{addvar::name::1}}", "Add to a number, or append to a string. Resolves to nothing."),
    entry("incvar", &[], Variables, "{{incvar::name}}", "Add one and resolve to the new value."),
    entry("decvar", &[], Variables, "{{decvar::name}}", "Subtract one and resolve to the new value."),
    entry("hasvar", &["varexists"], Variables, "{{hasvar::name}}", "true or false, depending on whether the variable has been set."),
    entry("deletevar", &["flushvar"], Variables, "{{deletevar::name}}", "Forget a variable. Resolves to nothing."),
    entry("setglobalvar", &[], Variables, "{{setglobalvar::name::value}}", "As setvar, but shared by every chat rather than scoped to this one."),
    entry("getglobalvar", &[], Variables, "{{getglobalvar::name}}", "Read an app-wide variable."),
    entry("addglobalvar", &[], Variables, "{{addglobalvar::name::1}}", "As addvar, app-wide."),
    entry("incglobalvar", &[], Variables, "{{incglobalvar::name}}", "As incvar, app-wide."),
    entry("decglobalvar", &[], Variables, "{{decglobalvar::name}}", "As decvar, app-wide."),
    entry("hasglobalvar", &["globalvarexists"], Variables, "{{hasglobalvar::name}}", "As hasvar, app-wide."),
    entry("deleteglobalvar", &["flushglobalvar"], Variables, "{{deleteglobalvar::name}}", "As deletevar, app-wide."),
    entry("description", &[], Card, "{{description}}", "The card's description field."),
    entry("personality", &[], Card, "{{personality}}", "The card's personality field."),
    entry("scenario", &[], Card, "{{scenario}}", "The scenario — this chat's override if it has one, otherwise the card's."),
    entry("persona", &[], Card, "{{persona}}", "Your persona's description."),
    entry("mesexamples", &["mesexamplesraw"], Card, "{{mesExamples}}", "The card's example messages."),
    entry("charversion", &["char_version"], Card, "{{charVersion}}", "The card's version string."),
    entry("charprompt", &[], Card, "{{charPrompt}}", "The card's own system prompt."),
    entry("charjailbreak", &["charinstruction"], Card, "{{charJailbreak}}", "The card's post-history instructions."),
    entry("creatornotes", &[], Card, "{{creatorNotes}}", "The card's creator notes."),
    entry("lastmessage", &["lastchatmessage"], Chat, "{{lastMessage}}", "The most recent message, whoever wrote it."),
    entry("lastusermessage", &[], Chat, "{{lastUserMessage}}", "The most recent thing you said."),
    entry("lastcharmessage", &[], Chat, "{{lastCharMessage}}", "The most recent thing the character said."),
    entry("time", &[], Time, "{{time}}", "The current time, as 4:05 PM."),
    entry("date", &[], Time, "{{date}}", "The current date, as March 9, 2026."),
    entry("weekday", &[], Time, "{{weekday}}", "The current day of the week."),
    entry("isotime", &[], Time, "{{isotime}}", "The current time, as 16:05:23."),
    entry("isodate", &[], Time, "{{isodate}}", "The current date, as 2026-03-09."),
    entry("model", &[], Generation, "{{model}}", "The model this request is going to."),
    entry("maxcontext", &["maxcontexttokens"], Generation, "{{maxContext}}", "The preset's context size."),
    entry("maxresponse", &["maxresponsetokens"], Generation, "{{maxResponse}}", "The preset's reply size."),
    entry("maxprompt", &["maxprompttokens"], Generation, "{{maxPrompt}}", "Context minus reply — the budget the prompt is packed into."),
    entry("reverse", &[], Utility, "{{reverse::text}}", "The argument, backwards."),
    entry("newline", &[], Utility, "{{newline}}", "A line break, for places a real one is awkward to type."),
    entry("trim", &[], Utility, "{{trim}}", "Eats the whitespace around itself, including the surrounding line breaks."),
    entry("noop", &[], Utility, "{{noop}}", "Nothing at all. Useful for keeping a prompt from being empty."),
    entry("//", &[], Utility, "{{// a note to yourself}}", "A comment. Never reaches the model."),
];

impl Entry {
    /// What is written when it is picked, and where in that the caret goes: to whatever it takes,
    /// which is left out, or behind it.
    fn written(&self) -> (String, usize) {
        let inside = |text: String| (text.len() - "}}".len(), text);
        let (caret, text) = match self.usage.split_once("::") {
            Some((name, _)) => inside(format!("{name}::}}}}")),
            None if self.name == "//" => inside("{{// }}".into()),
            None => (self.usage.len(), self.usage.into()),
        };
        (text, caret)
    }
}

/// The macros a name could still become: those that start with it, then those that have it in them.
pub fn search(name: &str) -> Vec<&'static Entry> {
    let name = js::trim(name).to_lowercase();
    let (mut found, rest): (Vec<_>, Vec<_>) = CATALOG.iter().partition(|entry| entry.name.starts_with(&name));
    found.extend(rest.into_iter().filter(|entry| entry.name.contains(&name)));
    found
}

/// A macro whose name is being typed.
#[derive(Debug, PartialEq, Eq)]
pub struct Unfinished {
    /// From its braces to the caret, which is what picking one replaces.
    pub range: Range<usize>,
    pub entries: Vec<&'static Entry>,
}

/// Only while the name is typed. Somebody writing what a macro takes has found it already, and a
/// list would be in their way.
pub fn unfinished(text: &str, caret: usize) -> Option<Unfinished> {
    let before = text.get(..caret)?;
    let start = before.rfind("{{")?;
    let name = js::trim_start(&before[start + 2..]);
    if before[start + 2..].contains(['{', '}', '\n']) || name.contains(|c| js::is_space(c) || c == ':') {
        return None;
    }
    let entries = search(name);
    (!entries.is_empty()).then_some(Unfinished { range: start..caret, entries })
}

/// The text with this macro in it, and where the caret goes.
pub fn finish(text: &str, range: Range<usize>, entry: &Entry) -> (String, usize) {
    let (written, caret) = entry.written();
    let caret = range.start + caret;
    (format!("{}{written}{}", &text[..range.start], &text[range.end..]), caret)
}

#[cfg(test)]
mod tests {
    use super::super::{ACTIONS, VALUES};
    use super::*;

    #[test]
    fn every_macro_there_is_can_be_found() {
        let named: Vec<&str> =
            CATALOG.iter().flat_map(|entry| entry.also.iter().copied().chain([entry.name])).collect();
        let unknown: Vec<_> = ACTIONS.iter().chain(VALUES).filter(|name| !named.contains(name)).collect();
        assert!(unknown.is_empty(), "nobody can find out about {unknown:?}");
        for name in named.iter().filter(|name| **name != "//" && **name != "trim") {
            assert!(ACTIONS.contains(name) || VALUES.contains(name), "there is no {name}");
        }
    }

    #[test]
    fn picking_one() {
        let pick = |text: &str, caret| {
            let macros = unfinished(text, caret).unwrap();
            finish(text, macros.range, macros.entries[0])
        };
        assert_eq!(pick("Hello {{us, there", 10), ("Hello {{user}}, there".into(), 14));
        // Whatever it takes comes next, so that is where the caret is.
        assert_eq!(pick("{{ ro", 5), ("{{roll::}}".into(), 8));
        assert_eq!(pick("{{//", 4), ("{{// }}".into(), 5));
        for (text, caret) in
            [("{{roll::1d", 10), ("{{char}} x", 10), ("{{a\nb", 5), ("{{nothing like it", 17), ("{ch", 3)]
        {
            assert_eq!(unfinished(text, caret), None, "{text}");
        }
    }
}
