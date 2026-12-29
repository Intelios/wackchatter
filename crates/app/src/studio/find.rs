//! What there is to find something in on a card: all of it, whichever part of it is open.

use rune::TextEdit;
use wackchatter_engine::studio::Greeting;
use wackchatter_story::card::work::{Section, TEXTS};

use super::{Spot, Studio};
use crate::app::App;
use crate::find::{Place, Text};

/// The part of the card a place is in.
fn section(spot: Spot) -> Section {
    match spot {
        Spot::Name | Spot::Text("creator" | "character_version") => Section::Identity,
        Spot::Text(key) => {
            TEXTS.iter().find(|(text, ..)| *text == key).map_or(Section::Metadata, |(_, section, _)| *section)
        }
        Spot::Greeting(_) => Section::Greetings,
        Spot::Said(..) => Section::Examples,
        Spot::Update(_) | Spot::Label(_) | Spot::Adding(_) => Section::Metadata,
    }
}

/// The greeting a place is, if it is one.
fn greeting(spot: Spot) -> Option<Greeting> {
    match spot {
        Spot::Text("first_mes") => Some(Greeting::First),
        Spot::Greeting(id) => Some(Greeting::Other(id)),
        _ => None,
    }
}

impl Studio {
    /// Whether its field is on the page.
    fn shows(&self, spot: Spot) -> bool {
        let picked = greeting(spot).is_none_or(|greeting| greeting == self.greeting && !self.reads);
        section(spot) == self.section && picked
    }

    #[cfg(test)]
    pub fn shown_section(&self) -> Section {
        self.section
    }

    /// What a greeting says, by its place after the first message.
    #[cfg(test)]
    pub fn greeting_says(&self, n: usize) -> &str {
        self.work.as_ref().map_or("", |work| &work.greetings()[n].1)
    }

    /// A field, and what it is called.
    pub fn field(&mut self, spot: Spot) -> Option<(&mut TextEdit, String)> {
        self.fields.get_mut(&spot).map(|edit| (edit, spot.key()))
    }
}

/// What a word of a list is called.
pub fn word(list: &str, at: usize, word: &str) -> String {
    format!("{list} {at} {word}")
}

impl App {
    /// Everything on the card, in the order its parts have.
    pub fn say_card<'a>(&'a self, texts: &mut Vec<Text<'a>>) -> bool {
        let state = &self.studio;
        let Some(work) = &state.work else { return false };
        let say = |spot: Spot, texts: &mut Vec<Text<'a>>| {
            if let Some(edit) = state.fields.get(&spot) {
                let key = state.shows(spot).then(|| spot.key());
                texts.push(Text::new(Place::Spot(spot), key, &*edit.text));
            }
        };
        let words = |list: &'static str, texts: &mut Vec<Text<'a>>| {
            for (at, one) in work.list(list).into_iter().enumerate() {
                let key = (state.section == Section::Metadata).then(|| word(list, at, one));
                texts.push(Text::new(Place::Word(list, one.to_owned()), key, one));
            }
        };
        let first = ["creator", "character_version", "description", "personality", "scenario", "first_mes"];
        for spot in std::iter::once(Spot::Name).chain(first.map(Spot::Text)) {
            say(spot, texts);
        }
        for (id, _) in work.greetings() {
            say(Spot::Greeting(*id), texts);
        }
        match state.talks.as_ref().filter(|_| !state.raw) {
            Some(talks) => {
                for (n, talk) in talks.iter().enumerate() {
                    (0..talk.len()).for_each(|line| say(Spot::Said(n, line), texts));
                }
            }
            None => say(Spot::Text("mes_example"), texts),
        }
        say(Spot::Text("system_prompt"), texts);
        say(Spot::Text("post_history_instructions"), texts);
        self.say_card_book(work.book(), texts);
        words("tags", texts);
        say(Spot::Text("creator_notes"), texts);
        for (id, _) in work.updates() {
            say(Spot::Label(*id), texts);
            say(Spot::Update(*id), texts);
        }
        say(Spot::Text("nickname"), texts);
        words("source", texts);
        true
    }

    /// Goes to the part of the card a place is in, and to its greeting if it is one.
    pub fn show_spot(&mut self, spot: Spot) {
        let section = section(spot);
        if self.studio.section != section {
            self.show_section(section);
        }
        if let Some(greeting) = greeting(spot).filter(|_| !self.studio.shows(spot)) {
            if self.studio.reads {
                self.read_greeting_as(false);
            }
            self.pick_greeting(greeting);
        }
    }

    /// Goes to the lorebook of the card, if that isn't what is open.
    pub fn show_card_book(&mut self) {
        if self.is_crafting() && self.studio.section != Section::Lorebook {
            self.show_section(Section::Lorebook);
        }
    }
}
