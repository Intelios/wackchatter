//! What the Co-Creators are told and shown: their instructions, the samplers they write with, and the
//! cards and presets they learn from.

use std::path::Path;
use std::sync::Arc;

use serde_json::Value;
use wackchatter_library::{self as library, Job, Thinks};
use wackchatter_story::draft::Draft;
use wackchatter_story::preset::Preset;
use wackchatter_story::snippets::{self, Edit, Of};

use super::Service;
use crate::almanac::Almanac;
use crate::cocreator::{self, Desk, Kind, Reference};
use crate::transcript::Speaker;
use crate::workshop::{self, Example, Examples, Workshop};

/// The names on a list in what a session has to learn from.
fn named<'a>(desk: &'a Desk, list: &str) -> impl Iterator<Item = &'a str> {
    let names = desk.setting("examples").and_then(|chosen| chosen.get(list)).and_then(Value::as_array);
    names.into_iter().flatten().filter_map(Value::as_str)
}

impl super::chats::Stocked {
    fn co_creators(&self) -> Option<&Value> {
        self.shelf.settings.get("coCreator")
    }

    /// What is set for all sessions, for the window to show.
    pub(super) fn workshop(&mut self, almanac: &Almanac) -> Workshop {
        let kept = self.shelf.library.reference_presets().unwrap_or_default().into();
        let settings = &self.shelf.settings;
        let (side, bench) = (settings.pick(Job::SideChat), settings.pick(Job::Bench));
        let side = side.map(|pick| self.picked(pick, Thinks::Side, almanac));
        let bench = bench.map(|pick| self.picked(pick, Thinks::Chat, almanac));
        Workshop { kept, side, bench, ..Workshop::read(self.co_creators()) }
    }

    /// Whose instructions a session begins with: the ones somebody wrote, or the app's own.
    pub(super) fn told(&self, kind: Kind) -> Arc<str> {
        workshop::told(self.co_creators().and_then(Value::as_object), kind).text
    }

    /// Whether what a Co-Creator writes is shown while it does.
    pub(super) fn shows_creating(&self) -> bool {
        self.co_creators().and_then(|all| all.get("streaming")).and_then(Value::as_bool).unwrap_or(true)
    }

    fn parts(&self, desk: &Desk) -> Vec<&'static str> {
        let here = desk.setting("examples").and_then(|chosen| chosen.get("fields"));
        workshop::parts(here, self.co_creators().and_then(|all| all.get("exampleFields")))
    }

    fn example_card(&self, card: &str, parts: &[&'static str]) -> Option<Reference> {
        let shown = |place: &str| match place.split('/').next().unwrap_or_default() {
            "name" => true,
            "greeting" | "greetings" => parts.contains(&"alternate_greetings"),
            "entry" | "entries" => parts.contains(&"character_book"),
            field => parts.contains(&field),
        };
        let card = self.shelf.library.character(card).ok()??;
        Some(Reference { name: card.name().to_owned(), draft: Draft::of_card(&card.card).part(shown) })
    }

    fn example_preset(&self, name: &str, kept: bool) -> Option<Reference> {
        let library = &self.shelf.library;
        let preset = if kept { library.reference_preset(name) } else { library.preset(name) };
        Some(Reference { draft: Draft::of_preset(&preset.ok()??), name: name.to_owned() })
    }

    /// The person's own presets that every session about one has to learn from.
    fn own_references(&self) -> Vec<&str> {
        let names = self.co_creators().and_then(|all| all.get("referencePresets")).and_then(Value::as_array);
        names.into_iter().flatten().filter_map(Value::as_str).collect()
    }

    /// The presets a session has to learn from, and whether each is only there for that. Nobody has to remember
    /// to give it any: whatever was added once is there in all of them.
    fn preset_names(&self, desk: &Desk) -> Vec<(String, bool)> {
        let kept = self.shelf.library.reference_presets().unwrap_or_default().into_iter().map(|name| (name, true));
        // A session could have some of its own for a while.
        let own = self.own_references().into_iter().chain(named(desk, "presets"));
        let mut all: Vec<(String, bool)> = Vec::new();
        for one in kept.chain(own.map(|name| (name.to_owned(), false))) {
            // A preset has nothing to learn from itself.
            if !all.contains(&one) && (one.1 || desk.file() != Some(&*one.0)) {
                all.push(one);
            }
        }
        all
    }

    /// What a session has to learn from. What isn't there any more is left out.
    pub(super) fn references(&self, desk: &Desk) -> Vec<Reference> {
        let mut all: Vec<Reference> = match desk.kind() {
            Kind::Card => {
                let parts = self.parts(desk);
                named(desk, "cards").filter_map(|card| self.example_card(card, &parts)).collect()
            }
            Kind::Preset => {
                let names = self.preset_names(desk);
                names.iter().filter_map(|(name, kept)| self.example_preset(name, *kept)).collect()
            }
        };
        // The model asks for them by name.
        for at in 1..all.len() {
            let (before, name) = (&all[..at], &all[at].name);
            let taken = |name: &str| before.iter().any(|other| other.name == name);
            if taken(name) {
                let free = (2..).map(|n| format!("{name} ({n})")).find(|name| !taken(name));
                all[at].name = free.unwrap_or_default();
            }
        }
        all
    }

    /// The same for the window: everything that was picked, and what it comes to.
    pub(super) fn examples(&self, desk: &Desk, count: impl Fn(&str) -> usize) -> Examples {
        let parts = self.parts(desk);
        let nobody = |name: &str| Arc::new(Speaker { name: name.to_owned(), ..Speaker::default() });
        let picked: Vec<Example> = match desk.kind() {
            Kind::Card => {
                let one = |card: &str| {
                    let example = self.example_card(card, &parts);
                    let who = self.people.iter().find(|person| *person.card == *card);
                    let name = card.strip_suffix(".png").unwrap_or(card);
                    Example {
                        id: card.into(),
                        kept: false,
                        who: who.map_or_else(|| nobody(name), |person| Arc::clone(&person.who)),
                        tokens: example.map(|example| count(&cocreator::example(&example))),
                    }
                };
                named(desk, "cards").map(one).collect()
            }
            Kind::Preset => {
                let one = |name: &str, kept: bool| Example {
                    id: name.into(),
                    kept,
                    who: nobody(name),
                    tokens: self.example_preset(name, kept).map(|_| 0),
                };
                self.preset_names(desk).iter().map(|(name, kept)| one(name, *kept)).collect()
            }
        };
        Examples { tokens: picked.iter().filter_map(|one| one.tokens).sum(), picked: picked.into(), parts }
    }

    /// The preset whose samplers a session writes with: its own, or the one for all of them. Without either a
    /// character is written as freely as the chats, and a preset is changed with a steady hand, as in 3.3.
    pub(super) fn samplers(&self, desk: &Desk) -> Option<Arc<Preset>> {
        let named = |name: &str| self.shelf.library.preset(name).ok()?.map(Arc::new);
        let chats = || self.shelf.working.as_ref().map(|working| Arc::clone(working.preset()));
        let own = match desk.setting("preset") {
            Some(Value::String(name)) => named(name),
            // Somebody has this one follow the chats, whatever the others do.
            Some(Value::Bool(false)) => return chats(),
            _ => self.co_creators().and_then(|all| all.get("presetId")).and_then(Value::as_str).and_then(named),
        };
        own.or_else(|| {
            let preset = chats()?;
            Some(Arc::new(if desk.kind() == Kind::Card { preset.without_penalties() } else { preset.steady() }))
        })
    }
}

impl Service {
    /// Changes the list of what there is to say to a Co-Creator with a click.
    pub(super) fn change_creator_commands(&mut self, edit: Edit) {
        let all = self.stock.as_ref().and_then(|stock| stock.co_creators()?.get("quickCommands").cloned());
        self.put("coCreator/quickCommands", snippets::edit(all.as_ref(), Of::Commands, edit));
    }

    /// Has every session about a preset learn from this one of the person's own, or not any more.
    pub(super) fn learn_from(&mut self, name: &str, on: bool) {
        let Some(stock) = &self.stock else { return };
        let mut names = stock.own_references();
        names.retain(|other| *other != name);
        names.extend(on.then_some(name));
        let names = Value::from(names);
        for sitting in &mut self.sittings {
            sitting.forget_examples();
            if !on {
                sitting.put_away(name);
            }
        }
        self.put("coCreator/referencePresets", names);
    }

    /// Takes a file along as a preset that is only there to learn from.
    pub(super) fn keep_reference(&mut self, file: &Path) -> library::Result<()> {
        let Some(stock) = &self.stock else { return Ok(()) };
        let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        match std::fs::read_to_string(file) {
            Ok(text) => match stock.shelf.library.add_reference_preset(&name, &text)? {
                Some(_) => self.sittings.iter_mut().for_each(|sitting| sitting.forget_examples()),
                None => self.refuse("This file doesn't hold a preset."),
            },
            Err(why) => self.refuse(&format!("This file can't be read: {why}")),
        }
        self.show_people();
        self.show_session();
        Ok(())
    }

    pub(super) fn drop_reference(&mut self, name: &str) -> library::Result<()> {
        let Some(stock) = &self.stock else { return Ok(()) };
        stock.shelf.library.remove_reference_preset(name)?;
        self.sittings.iter_mut().for_each(|sitting| sitting.forget_examples());
        self.show_people();
        self.show_session();
        Ok(())
    }
}
