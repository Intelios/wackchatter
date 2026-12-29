//! The island opened on anything at all, by its name. ⌘K gets there from anywhere.

use std::borrow::Cow;
use std::sync::Arc;

use rune::{Cx, El, Icon, Key, KeyEvent, TextEdit, Tx};
use wackchatter_engine::cocreator::Kind;
use wackchatter_engine::{Command, Person, Sit, Speaker, by_use};
use wackchatter_story::card::work::Section;

use super::options::{count, end, face_of, feet, field, foot, list, option, seek, sign};
use super::{over, pane};
use crate::app::App;
use crate::icons;
use crate::margin::Tool;
use crate::popup::{Pane, Popup};
use crate::settings::{Entry, Place};

/// The field's key.
const FIELD: &str = "search";
/// Nobody reads further down than this before they type another letter.
const SHOWN: usize = 9;
/// Everything in the window that isn't the list.
const REST: f32 = 200.0;

#[derive(Default)]
pub struct Search {
    edit: TextEdit,
    /// The one Return opens.
    hot: usize,
    /// Only chats are looked for, and all of them are there.
    chats: bool,
}

/// Something that can be gone to.
struct Found<'a> {
    /// What it is, or when it was.
    kind: Cow<'static, str>,
    label: String,
    about: String,
    /// More words it answers to.
    words: &'static str,
    sign: Sign<'a>,
    to: To,
}

enum Sign<'a> {
    Face { who: &'a Speaker, yours: bool },
    Icon(&'static Icon),
}

#[derive(Clone, Debug, PartialEq)]
enum To {
    /// The chat last used with a character, by their card.
    Character(String),
    Chat(String),
    Tool(Tool),
    Setting(Place),
    Persona(String),
    /// The Co-Creators, with what there is of one kind.
    Creators(Kind),
    Session(Arc<str>),
    /// The Studio, with every card or with this one.
    Studio(Option<String>),
    Arena,
    /// A part of the card that is open there.
    Section(Section),
}

impl App {
    /// Opens the search from wherever somebody is, or closes it.
    pub fn turn_search(&mut self, tx: &mut Tx) {
        if self.popup == Some(Popup::Island(Pane::Search)) { self.fold_island(tx) } else { self.search(tx) }
    }

    pub fn search(&mut self, tx: &mut Tx) {
        self.open_island(Pane::Search, tx);
        self.send(Command::Sessions(Sit::Look));
        self.island.search = Search::default();
        tx.focus_when_shown(FIELD, false);
    }

    /// The same among the chats alone, every one of them.
    pub fn search_chats(&mut self, tx: &mut Tx) {
        self.search(tx);
        self.island.search.chats = true;
    }

    /// Every chat, the last one used first.
    fn all_chats(&self) -> impl Iterator<Item = Found<'_>> {
        let dates = self.dates.borrow();
        self.view.chats.iter().map(move |line| Found {
            kind: dates.words(line.chat.modified).unwrap_or_default().into(),
            label: line.character.name.clone(),
            about: match line.chat.title.trim() {
                "" | "New chat" => line.said.to_string(),
                title => title.to_owned(),
            },
            words: "",
            sign: Sign::Face { who: &line.character, yours: false },
            to: To::Chat(line.chat.id.clone()),
        })
    }

    /// What there is to go to in the Studio: the last few cards, the parts of the one that is open, and
    /// then every other card.
    fn on_the_desk(&self) -> impl Iterator<Item = Found<'_>> {
        let open = self.crafted().map(|open| &open.card);
        let mut people: Vec<&Arc<Person>> =
            self.view.people.iter().filter(|person| Some(&person.card) != open).collect();
        people.sort_by_key(|person| std::cmp::Reverse(person.facts.modified));
        let mut cards = people.into_iter().map(|person| Found {
            kind: "Card".into(),
            label: person.who.name.clone(),
            about: person.facts.folder.clone(),
            words: "",
            sign: Sign::Face { who: &person.who, yours: false },
            to: To::Studio(Some(person.card.to_string())),
        });
        let sections = Section::ALL.into_iter().filter(move |_| open.is_some()).map(|section| Found {
            kind: "Section".into(),
            label: section.name().into(),
            about: String::new(),
            words: "",
            sign: Sign::Icon(&icons::CHEVRON_RIGHT),
            to: To::Section(section),
        });
        let first: Vec<_> = cards.by_ref().take(3).collect();
        first.into_iter().chain(sections).chain(cards)
    }

    /// Everything there is, the likeliest first.
    fn places(&self) -> impl Iterator<Item = Found<'_>> {
        let view = &self.view;
        let here = view.chat.as_ref().map(|chat| &*chat.card);
        // Whoever is on screen, those talked to before them, and then the rest by name.
        let talked_to = here.into_iter().chain(view.chats.iter().map(|line| &*line.chat.character));
        let recent = talked_to.filter_map(|card| view.people.iter().find(|one| *one.card == *card));
        let mut people: Vec<&Arc<Person>> = Vec::with_capacity(view.people.len());
        for person in recent.chain(view.people.iter()) {
            if !people.iter().any(|one| Arc::ptr_eq(one, person)) {
                people.push(person);
            }
        }
        let people = people.into_iter().map(|person| Found {
            kind: "Character".into(),
            label: person.who.name.clone(),
            about: person.intro.to_string(),
            words: "",
            sign: Sign::Face { who: &person.who, yours: false },
            to: To::Character(person.card.to_string()),
        });
        // Chats with whoever is on screen, before those with others.
        let (near, far): (Vec<_>, Vec<_>) = view.chats.iter().partition(|line| Some(&*line.chat.character) == here);
        let chats = near.into_iter().chain(far).map(|line| Found {
            kind: "Chat".into(),
            label: line.chat.title.clone(),
            about: format!("{} · {}", line.character.name, count(line.chat.messages, "message")),
            words: "",
            sign: Sign::Icon(&icons::CHAT),
            to: To::Chat(line.chat.id.clone()),
        });
        let tools = Tool::all().filter(|tool| self.has(*tool)).map(|tool| Found {
            kind: "Tool".into(),
            label: tool.name().to_owned(),
            about: String::new(),
            words: "",
            sign: Sign::Icon(tool.sign()),
            to: To::Tool(tool),
        });
        let creators = [
            (Kind::Card, "Character Co-Creator", &icons::SPARKLES, "new character card make write create"),
            (Kind::Preset, "Preset Co-Creator", &icons::SLIDERS, "bench test edit prompt"),
        ];
        let creators = creators.into_iter().map(|(kind, name, sign, words)| Found {
            kind: "Tool".into(),
            label: name.into(),
            about: String::new(),
            words,
            sign: Sign::Icon(sign),
            to: To::Creators(kind),
        });
        let studio = std::iter::once(Found {
            kind: "Tool".into(),
            label: "Studio".into(),
            about: String::new(),
            words: "new character card make write edit by hand",
            sign: Sign::Icon(&icons::STUDIO),
            to: To::Studio(None),
        });
        let arena = std::iter::once(Found {
            kind: "Tool".into(),
            label: "Arena".into(),
            about: String::new(),
            words: "compare models benchmark blind tournament leaderboard rating",
            sign: Sign::Icon(&icons::ARENA),
            to: To::Arena,
        });
        let sessions = view.sessions.iter().map(|line| Found {
            kind: "Session".into(),
            label: line.who.name.clone(),
            about: line.about.last.clone(),
            words: "co-creator",
            sign: match line.kind {
                Kind::Card => Sign::Face { who: &line.who, yours: false },
                Kind::Preset => Sign::Icon(&icons::SLIDERS),
            },
            to: To::Session(Arc::clone(&line.id)),
        });
        let settings = self.settings().map(|Entry { place, label, about, words, sign }| Found {
            kind: "Setting".into(),
            label: label.into_owned(),
            about: about.to_owned(),
            words,
            sign: Sign::Icon(sign),
            to: To::Setting(place),
        });
        let personas = by_use(&view.desk.personas, &view.desk.recent).into_iter().map(|one| Found {
            kind: "Persona".into(),
            label: one.title(),
            about: one.intro.to_string(),
            words: "",
            sign: Sign::Face { who: &one.who, yours: true },
            to: To::Persona(one.id.to_string()),
        });
        // With the Co-Creators, their sessions are what somebody looks for.
        let (first, later) = if self.is_creating() { (Some(sessions), None) } else { (None, Some(sessions)) };
        let first = first
            .into_iter()
            .flatten()
            .chain(people)
            .chain(chats)
            .chain(tools)
            .chain(creators)
            .chain(studio)
            .chain(arena);
        first.chain(later.into_iter().flatten()).chain(settings).chain(personas)
    }

    /// What answers to what was typed. Of those that do, the ones that are called that come before
    /// the ones that only mention it.
    fn found(&self) -> Vec<Found<'_>> {
        let wanted = self.island.search.edit.text.trim().to_lowercase();
        let chats = self.island.search.chats;
        if chats && wanted.is_empty() {
            return self.all_chats().collect();
        }
        if self.is_crafting() && wanted.is_empty() {
            return self.on_the_desk().collect();
        }
        if wanted.is_empty() {
            let here = self.view.chat.as_ref().map(|chat| &*chat.card);
            let creating = self.is_creating();
            let on_screen = self.session().map(|session| &session.id);
            let near = |found: &Found<'_>| match &found.to {
                // Personas wait to be asked for by name, and so do settings and chats with other people.
                To::Persona(_) | To::Setting(_) => false,
                To::Session(id) => creating && on_screen != Some(id),
                To::Chat(id) => {
                    let line = self.view.chats.iter().find(|line| line.chat.id == *id);
                    line.is_some_and(|line| Some(&*line.chat.character) == here)
                }
                To::Character(_) | To::Tool(_) | To::Creators(_) | To::Studio(_) | To::Arena => true,
                To::Section(_) => false,
            };
            return self.places().filter(near).take(SHOWN).collect();
        }
        let rank = |found: &Found<'_>| {
            let label = found.label.to_lowercase();
            let begins = |text: &str| text.starts_with(&wanted);
            if begins(&label) || label.split(|c: char| !c.is_alphanumeric()).any(begins) {
                Some(0)
            } else if label.contains(&wanted) {
                Some(1)
            } else {
                let Found { label, about, kind, words, .. } = found;
                let rest = format!("{label} {about} {kind} {words}").to_lowercase();
                rest.contains(&wanted).then_some(2)
            }
        };
        let all: Box<dyn Iterator<Item = Found<'_>>> = match (self.is_crafting(), chats) {
            (true, _) => Box::new(self.on_the_desk()),
            (_, true) => Box::new(self.all_chats()),
            _ => Box::new(self.places()),
        };
        let mut found: Vec<_> = all.filter_map(|found| Some((rank(&found)?, found))).collect();
        found.sort_by_key(|(rank, _)| *rank);
        let most = if chats { usize::MAX } else { SHOWN };
        found.into_iter().map(|(_, found)| found).take(most).collect()
    }

    fn search_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let found = self.found().len();
        let hot = self.island.search.hot.min(found.saturating_sub(1));
        match event.key {
            Key::Down => self.island.search.hot = (hot + 1).min(found.saturating_sub(1)),
            Key::Up => self.island.search.hot = hot.saturating_sub(1),
            Key::Enter => {
                if let Some(to) = self.found().get(hot).map(|found| found.to.clone()) {
                    self.go(to, tx);
                }
            }
            _ => return false,
        }
        true
    }

    fn go(&mut self, to: To, tx: &mut Tx) {
        self.fold_island(tx);
        match to {
            To::Character(card) => self.go_to(card),
            To::Chat(id) => self.open_chat(id, tx),
            To::Tool(tool) => self.open_tool(Some(tool), tx),
            To::Setting(place) => self.show_setting(&place, tx),
            To::Persona(id) => self.play_as(Some(id)),
            To::Creators(kind) => self.list_sessions(Some(kind), tx),
            To::Session(id) => self.open_session(&id, tx),
            To::Studio(card) if self.is_crafting() => self.take_card(card),
            To::Studio(card) => self.come_to_studio(card, tx),
            To::Section(section) => self.show_section(section),
            To::Arena => self.come_to_arena(tx),
        }
    }

    /// Goes to the chat last used with a character, unless that is where somebody is already.
    pub fn go_to(&mut self, card: String) {
        self.popup = None;
        if self.view.chat.as_ref().is_none_or(|chat| *chat.card != *card) {
            self.send(Command::GoTo(card));
        }
    }
}

pub fn view(app: &App, cx: &Cx<App>) -> El {
    let theme = &app.look.theme;
    let search = &app.island.search;
    let found = app.found();
    let hot = search.hot.min(found.len().saturating_sub(1));
    let (label, hint) = if search.chats {
        ("Search your chats", "Who with, or what it is called")
    } else if app.is_crafting() {
        let hint = if app.crafted().is_some() { "Another card, or a section of this one" } else { "Find a card" };
        ("Find a card", hint)
    } else if app.is_creating() {
        ("Search everything", "Jump to a session, a character or a chat")
    } else {
        ("Search everything", "Jump to a character, chat, persona or tool")
    };
    let field = field(&search.edit, FIELD, label, hint, theme)
        .controls("list")
        .on_edit(|app: &mut App| &mut app.island.search.edit)
        .on_input_key(|app: &mut App, event: &KeyEvent, tx: &mut Tx| app.search_key(event, tx))
        .on_input_change(|app: &mut App, _: &mut Tx| app.island.search.hot = 0);
    let nothing = found.is_empty().then(|| {
        let nothing = format!("Nothing matches “{}”.", search.edit.text.trim());
        feet([foot(nothing, theme)])
    });
    let options = found.iter().enumerate().map(|(n, found)| {
        let before = match &found.sign {
            Sign::Face { who, yours } => face_of(who, *yours, theme),
            Sign::Icon(icon) => sign(icon, theme),
        };
        let to = found.to.clone();
        let option = option(before, &found.label, &found.about, Some(end(&*found.kind, theme)), theme)
            .key(format!("{to:?}"))
            .role("option")
            .label(found.label.clone())
            .checked(n == hot)
            // The keyboard stays in the field, and goes down the list with the arrows.
            .tab_index(-1)
            .preserve_focus_on_press(true)
            // Only a pointer that moves: the list changes under one that rests there while somebody types.
            .on_pointer_move(move |app: &mut App, _| app.island.search.hot = n)
            .on_press(move |app: &mut App, tx: &mut Tx| app.go(to.clone(), tx));
        if n == hot { option.fill(over()) } else { option }
    });
    let options: Vec<El> = options.collect();
    let tallest = (cx.window_height() - REST).clamp(120.0, 540.0);
    let list = list(tallest).role("listbox").children(options).children(nothing);
    let keys = feet([foot("↑ ↓ to move, Return to open", theme), foot("Esc closes", theme)]);
    // What is found is there at once: it changes with every letter.
    pane(600.0).child(seek(field, None, theme)).child(list.instant_changes()).child(keys)
}
