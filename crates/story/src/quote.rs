//! What somebody says aloud, for wherever there is room for one line of theirs and no more.

use std::sync::LazyLock;

use regress::{Match, Regex};

use crate::card::named;
use crate::js;

/// Whatever is said is quoted until it is this long, in letters. Many begin with a word or two, and
/// then it says who is talking.
const ENOUGH: usize = 40;

/// The first thing `character` says in `text`, without its quotation marks and cut at a word once it
/// is longer than `most` letters. Nothing when nobody says anything.
///
/// What they do is no quote, and neither is speech inside of that. The two names are filled in, and
/// every other macro is left out.
pub fn quote(text: &str, character: &str, you: &str, most: usize) -> String {
    static LEFT_OUT: LazyLock<Regex> = LazyLock::new(|| pattern(r"\{\{[^}]*\}\}"));
    // Whichever begins first: what is stressed in a quote is no action, and what is quoted in an
    // action is no speech.
    static SPOKEN: LazyLock<Regex> =
        LazyLock::new(|| pattern("\\*[^*\\n]*\\*|\"([^\"\\n]+)\"|“([^”\\n]+)”|«([^»\\n]+)»"));
    static TAG: LazyLock<Regex> = LazyLock::new(|| pattern("<[^>]+>"));

    let text = LEFT_OUT.replace_all_with(&named(text, character, you), |_: &Match| String::new());
    let words = |spoken: &Match| {
        let inside = (1..=3).find_map(|n| spoken.group(n))?;
        let line = TAG.replace_all(&text[inside], " ");
        let line = line.replace(['*', '_', '`', '#', '~'], "");
        let words: Vec<&str> = line.split(js::is_space).filter(|word| !word.is_empty()).collect();
        Some(words.join(" ")).filter(|line| line.chars().any(char::is_alphanumeric))
    };
    let (mut line, mut until) = (String::new(), 0);
    for spoken in SPOKEN.find_iter(&text) {
        // What comes in another paragraph may be somebody else's, or much later.
        let goes_on = line.is_empty() || !text[until..spoken.start()].contains('\n');
        if !goes_on || line.chars().count() >= ENOUGH {
            break;
        }
        let Some(more) = words(&spoken) else { continue };
        if more.starts_with(char::is_uppercase) && line.ends_with(|last: char| last == ',' || last.is_alphanumeric()) {
            // Whoever wrote it needed the comma for “she says”, or left the full stop to that.
            line = format!("{}.", line.trim_end_matches(','));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(&more);
        until = spoken.end();
    }
    if line.ends_with([',', ';']) {
        // It went on after whoever said it.
        line.pop();
    }
    let Some((end, _)) = line.char_indices().nth(most) else { return line };
    let cut = &line[..end];
    // One very long word is cut where it is.
    let cut = cut.rfind(' ').filter(|space| *space * 5 > end * 3).map_or(cut, |space| &cut[..space]);
    format!("{}…", cut.trim_end_matches([' ', ',', ';', ':', '.', '!', '?', '…', '-']))
}

fn pattern(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a pattern of our own")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> String {
        quote(text, "Mika", "Rowan", 150)
    }

    #[test]
    fn it_is_the_first_line_they_speak() {
        assert_eq!(said("[Scene]: The officer sighs. \"Fine. You don't.\"\n\nThen: \"Go home.\""), "Fine. You don't.");
        assert_eq!(said("*She yawns.* “Still awake?”"), "Still awake?");
        assert_eq!(said("*\"not this\"* «Bonjour.»"), "Bonjour.");
        assert_eq!(said("*He says \"no\" twice.* \"*Yes.*\""), "Yes.");
        assert_eq!(said("\"…\" She looks up. \"**Oh.** It's <i>you</i>.\""), "Oh. It's you .", "dots say nothing");
        assert_eq!(said("[Scene]: She nods slowly and leaves."), "");
        assert_eq!(said("\"It never\nends"), "");
    }

    #[test]
    fn it_goes_on_after_whoever_says_it() {
        assert_eq!(said("\"Polite,\" she says. \"It wipes its feet.\""), "Polite. It wipes its feet.");
        assert_eq!(said("\"Seal it,\" she says, \"and *run*.\""), "Seal it, and run.");
        assert_eq!(said("\"You're late,\" she says."), "You're late");
        assert_eq!(said("\"No\", says Mika. \"Good\"."), "No. Good");
        let long = "\"One that says enough for a line of its own.\" She stops. \"And more.\"";
        assert_eq!(said(long), "One that says enough for a line of its own.");
    }

    #[test]
    fn names_are_filled_in_and_nothing_else() {
        assert_eq!(said("\"Hi {{user}}, I'm {{Char}}.{{random:a,b}}\""), "Hi Rowan, I'm Mika.");
    }

    #[test]
    fn a_long_line_is_cut_at_a_word() {
        let long = format!("\"{}\"", "word ".repeat(60));
        let cut = quote(&long, "", "", 40);
        assert!(cut.ends_with("word…") && cut.chars().count() <= 41, "{cut}");
        assert_eq!(quote("\"One, two, three\"", "", "", 9), "One, two…");
        assert_eq!(quote(&format!("\"{}\"", "ü".repeat(60)), "", "", 10), format!("{}…", "ü".repeat(10)));
    }
}
