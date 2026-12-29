//! What can be typed instead of a message: `/hide 3-5`, `/roll 2d6`.
//!
//! Text is a command when it starts with a slash, and a message when it doesn't. A command nobody
//! can read is a mistake and is never sent: that is how a typo would become something a character
//! says.

use crate::dice::Formula;
use crate::js;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// The messages from one to another, both counted from 0, or the last one.
    Hide(Option<(usize, usize)>),
    Unhide(Option<(usize, usize)>),
    Jump(usize),
    Rename(String),
    Reload,
    /// Reads the card, from what is looked for if anything is.
    Card(String),
    /// Plays as somebody, as nobody with `none`, or asks who when it is empty.
    Persona(String),
    Roll(Formula),
    /// Has the model write what you say next, with a word on how if there is any.
    Impersonate(String),
}

/// What is said about a command while it is typed.
#[derive(Debug, PartialEq, Eq)]
pub struct Help {
    pub name: &'static str,
    pub usage: &'static str,
    pub about: &'static str,
}

pub const HELP: [Help; 9] = [
    Help {
        name: "hide",
        usage: "/hide <index> or /hide <start>-<end>",
        about: "Hide messages from the prompt, keeping them in the transcript.",
    },
    Help {
        name: "unhide",
        usage: "/unhide <index> or /unhide <start>-<end>",
        about: "Show hidden messages to the prompt again.",
    },
    Help { name: "jump", usage: "/jump <message index>", about: "Scroll to a message by its zero-based index." },
    Help {
        name: "rename",
        usage: "/rename <new title>",
        about: "Retitle this chat, which is how it is labelled on the start screen.",
    },
    Help { name: "reload", usage: "/reload", about: "Save this chat and read it again from your library." },
    Help {
        name: "card",
        usage: "/card or /card <text to find>",
        about: "Read this character's card, optionally jumping to what you searched for.",
    },
    Help {
        name: "persona",
        usage: "/persona <name>, /persona none, or /persona",
        about: "Switch who you are writing as. On its own, opens the persona panel.",
    },
    Help {
        name: "roll",
        usage: "/roll 2d6+3, or /roll for 1d20",
        about: "Roll dice into the chat, where the character can read the result.",
    },
    Help {
        name: "impersonate",
        usage: "/impersonate or /impersonate <steering>",
        about: "Have the model write your next message, left in the composer to edit.",
    },
];

/// The commands a draft could still become.
#[derive(Debug, PartialEq, Eq)]
pub struct Suggestions {
    pub helps: Vec<&'static Help>,
    /// The name isn't finished, so whoever presses Return wants it finished and not sent.
    pub unfinished: bool,
}

/// `None` for a draft that is a message.
pub fn suggest(draft: &str) -> Option<Suggestions> {
    let rest = js::trim_start(draft).strip_prefix('/')?;
    let name = rest.split(js::is_space).next().unwrap_or("").to_lowercase();
    let helps: Vec<_> = HELP.iter().filter(|help| help.name.starts_with(&name)).collect();
    let unfinished = !rest.contains(js::is_space) && helps.iter().any(|help| help.name != name);
    Some(Suggestions { helps, unfinished })
}

/// Reads a command, or says what is wrong with it. `None` when it is a message.
pub fn read(text: &str) -> Option<Result<Command, String>> {
    let rest = js::trim(text).strip_prefix('/')?;
    let name = rest.split(js::is_space).next().unwrap_or("");
    Some(command(name, js::trim(&rest[name.len()..])))
}

fn command(name: &str, about: &str) -> Result<Command, String> {
    const JUMP: &str = "Usage: /jump <message index> (indices start at 0).";
    const RENAME: &str = "Usage: /rename <new title>.";
    const ROLL: &str = "Usage: /roll <formula>, e.g. /roll 2d6+3. On its own it rolls 1d20.";
    Ok(match name.to_lowercase().as_str() {
        "" => return Err("Enter a command after the slash, e.g. /hide 0-150.".into()),
        "hide" => Command::Hide(range("hide", about)?),
        "unhide" => Command::Unhide(range("unhide", about)?),
        "jump" if about.is_empty() => return Err(JUMP.into()),
        "jump" => Command::Jump(
            index(about).ok_or_else(|| format!("Could not parse \"{about}\" as a message index. {JUMP}"))?,
        ),
        "rename" if about.is_empty() => return Err(RENAME.into()),
        "rename" => Command::Rename(about.into()),
        "reload" if !about.is_empty() => return Err("`/reload` takes no arguments.".into()),
        "reload" => Command::Reload,
        "card" => Command::Card(about.into()),
        "persona" => Command::Persona(about.into()),
        "roll" => {
            let formula = Formula::parse(if about.is_empty() { "1d20" } else { about });
            Command::Roll(formula.ok_or_else(|| format!("Could not read \"{about}\" as a dice formula. {ROLL}"))?)
        }
        // The short one is SillyTavern's. It works, and only the long one is suggested.
        "impersonate" | "imp" => Command::Impersonate(about.into()),
        _ => return Err(format!("Unknown command \"/{name}\".")),
    })
}

/// A number with nothing around it.
fn index(text: &str) -> Option<usize> {
    let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    digits.then(|| text.parse().ok()).flatten()
}

fn range(name: &str, text: &str) -> Result<Option<(usize, usize)>, String> {
    let usage = || format!("Usage: /{name} <index> or /{name} <start>-<end> (indices start at 0).");
    if text.is_empty() {
        return Ok(None);
    }
    if let Some(at) = index(text) {
        return Ok(Some((at, at)));
    }
    let ends = text.split_once('-').and_then(|(start, end)| Some((index(js::trim(start))?, index(js::trim(end))?)));
    match ends {
        Some((start, end)) if start > end => {
            Err(format!("Reversed range {start}-{end} — the start must be at or before the end. {}", usage()))
        }
        Some(range) => Ok(Some(range)),
        None => Err(format!("Could not parse \"{text}\" as an index or range. {}", usage())),
    }
}

/// Whose name somebody meant: spelled out, or its beginning, or any part of it, whichever is first
/// to fit anybody. People have a name and perhaps a label, which tells two of the same name apart.
/// `Err` has everybody it could be, by their place in the list.
pub fn whom(query: &str, people: &[(&str, &str)]) -> Result<usize, Vec<usize>> {
    let query = query.to_lowercase();
    let spelled = |fits: fn(&str, &str) -> bool| -> Vec<usize> {
        let fits = |(_, (name, label)): &(usize, &(&str, &str))| {
            let (name, label) = (js::trim(name).to_lowercase(), js::trim(label).to_lowercase());
            let both = format!("{name} {label}");
            let words = if label.is_empty() { vec![name] } else { vec![name, both, label] };
            words.iter().any(|word| fits(word, &query))
        };
        people.iter().enumerate().filter(fits).map(|(at, _)| at).collect()
    };
    let ways: [fn(&str, &str) -> bool; 3] =
        [|word, query| word == query, |word, query| word.starts_with(query), |word, query| word.contains(query)];
    for way in ways {
        match spelled(way)[..] {
            [] => {}
            [one] => return Ok(one),
            ref several => return Err(several.to_vec()),
        }
    }
    Err(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_is_a_command_or_a_message() {
        assert_eq!(read("She waves / smiles."), None);
        assert_eq!(read("  /HIDE 3 - 5 "), Some(Ok(Command::Hide(Some((3, 5))))));
        assert_eq!(read("/hide"), Some(Ok(Command::Hide(None))));
        assert_eq!(read("/rename  A colder  night "), Some(Ok(Command::Rename("A colder  night".into()))));
        assert_eq!(read("/imp in a hurry"), Some(Ok(Command::Impersonate("in a hurry".into()))));
        let wrong = |text| read(text).unwrap().unwrap_err();
        assert_eq!(wrong("/giggle"), "Unknown command \"/giggle\".");
        assert!(wrong("/hide 5-2").starts_with("Reversed range 5-2 — "));
        assert!(wrong("/roll 2x6").starts_with("Could not read \"2x6\" as a dice formula."));
        assert_eq!(wrong("/reload now"), "`/reload` takes no arguments.");
    }

    #[test]
    fn a_name_is_finished_before_anything_is_sent() {
        let names = |draft| suggest(draft).map(|s| (s.helps.iter().map(|h| h.name).collect::<Vec<_>>(), s.unfinished));
        assert_eq!(names("hide"), None);
        assert_eq!(names("/r"), Some((vec!["rename", "reload", "roll"], true)));
        assert_eq!(names("/hide"), Some((vec!["hide"], false)));
        assert_eq!(names("/roll 2d6"), Some((vec!["roll"], false)));
        assert_eq!(names("/x"), Some((vec![], false)));
        assert_eq!(suggest("/").unwrap().helps.len(), HELP.len());
    }

    #[test]
    fn somebody_is_found_by_as_little_as_it_takes() {
        let people = [("Wren", ""), ("Wren", "Winter"), ("Renata", ""), ("Sam Vale", "")];
        assert_eq!(whom("wren winter", &people), Ok(1));
        assert_eq!(whom("WINTER", &people), Ok(1));
        // Both are called exactly that.
        assert_eq!(whom("wren", &people), Err(vec![0, 1]));
        assert_eq!(whom("rena", &people), Ok(2));
        assert_eq!(whom("vale", &people), Ok(3));
        assert_eq!(whom("mira", &people), Err(vec![]));
    }
}
