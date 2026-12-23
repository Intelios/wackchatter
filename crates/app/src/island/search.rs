//! The island opened on anything at all, by its name. ⌘K gets there from anywhere.

use std::sync::Arc;

use rune::{El, Icon, Key, KeyEvent, TextEdit, TextStyle, Tx, oklcha, row, text_input};
use wackchatter_engine::{Command, Person, Speaker, by_use};

use super::options::{count, end, face_of, feet, foot, list, option, sign};
use super::{over, pane};
use crate::app::App;
use crate::icons::{self, icon};
use crate::margin::Tool;
use crate::popup::{Pane, Popup};
use crate::theme::body;

/// The field's key.
const FIELD: &str = "search";
/// Nobody reads further down than this before they type another letter.
const SHOWN: usize = 9;

#[derive(Default)]
pub struct Search {
    edit: TextEdit,
    /// The one Return opens.
    hot: usize,
}

/// Something that can be gone to.
struct Found<'a> {
    kind: &'static str,
    label: String,
    about: String,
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
    Persona(String),
}

impl App {
    /// Opens the search from wherever somebody is, or closes it.
    pub fn turn_search(&mut self, tx: &mut Tx) {
        if self.popup == Some(Popup::Island(Pane::Search)) { self.fold_island(tx) } else { self.search(tx) }
    }

    pub fn search(&mut self, tx: &mut Tx) {
        self.open_island(Pane::Search, tx);
        self.island.search = Search::default();
        tx.focus_when_shown(FIELD, false);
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
            kind: "Character",
            label: person.who.name.clone(),
            about: person.intro.to_string(),
            sign: Sign::Face { who: &person.who, yours: false },
            to: To::Character(person.card.to_string()),
        });
        // Chats with whoever is on screen, before those with others.
        let (near, far): (Vec<_>, Vec<_>) = view.chats.iter().partition(|line| Some(&*line.chat.character) == here);
        let chats = near.into_iter().chain(far).map(|line| Found {
            kind: "Chat",
            label: line.chat.title.clone(),
            about: format!("{} · {}", line.character.name, count(line.chat.messages, "message")),
            sign: Sign::Icon(&icons::CHAT),
            to: To::Chat(line.chat.id.clone()),
        });
        let tools = Tool::all().filter(|tool| self.has(*tool)).map(|tool| Found {
            kind: "Tool",
            label: tool.name().to_owned(),
            about: String::new(),
            sign: Sign::Icon(tool.sign()),
            to: To::Tool(tool),
        });
        let personas = by_use(&view.desk.personas, &view.desk.recent).into_iter().map(|one| Found {
            kind: "Persona",
            label: one.title(),
            about: one.intro.to_string(),
            sign: Sign::Face { who: &one.who, yours: true },
            to: To::Persona(one.id.to_string()),
        });
        people.chain(chats).chain(tools).chain(personas)
    }

    /// What answers to what was typed. Of those that do, the ones that are called that come before
    /// the ones that only mention it.
    fn found(&self) -> Vec<Found<'_>> {
        let wanted = self.island.search.edit.text.trim().to_lowercase();
        if wanted.is_empty() {
            let here = self.view.chat.as_ref().map(|chat| &*chat.card);
            let near = |found: &Found<'_>| match &found.to {
                // Personas wait to be asked for by name, and so do chats with other people.
                To::Persona(_) => false,
                To::Chat(id) => {
                    let line = self.view.chats.iter().find(|line| line.chat.id == *id);
                    line.is_some_and(|line| Some(&*line.chat.character) == here)
                }
                To::Character(_) | To::Tool(_) => true,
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
                let rest = format!("{} {} {}", found.label, found.about, found.kind).to_lowercase();
                rest.contains(&wanted).then_some(2)
            }
        };
        let mut found: Vec<_> = self.places().filter_map(|found| Some((rank(&found)?, found))).collect();
        found.sort_by_key(|(rank, _)| *rank);
        found.into_iter().map(|(_, found)| found).take(SHOWN).collect()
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
            To::Tool(tool) => self.open_tool(Some(tool)),
            To::Persona(id) => self.play_as(Some(id)),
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

pub fn view(app: &App) -> El {
    let theme = &app.look.theme;
    let search = &app.island.search;
    let found = app.found();
    let hot = search.hot.min(found.len().saturating_sub(1));
    let writing = TextStyle { line_height: 22.5, ..body(15.0, 400.0) };
    let field = text_input(&search.edit, writing)
        .key(FIELD)
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(theme.text)
        .placeholder("Jump to a character, chat, persona or tool", theme.faint)
        .caret(theme.text, theme.selection)
        .no_focus_ring()
        .label_static("Search everything")
        .controls("list")
        .on_edit(|app: &mut App| &mut app.island.search.edit)
        .on_input_key(|app: &mut App, event: &KeyEvent, tx: &mut Tx| app.search_key(event, tx))
        .on_input_change(|app: &mut App, _: &mut Tx| app.island.search.hot = 0);
    let field = row()
        .w_full()
        .h(44.0)
        .items_center()
        .gap(10.0)
        .px(13.0)
        .radius(14.0)
        .fill(oklcha(1.0, 0.0, 0.0, 0.05))
        .border(1.0, oklcha(1.0, 0.0, 0.0, 0.06))
        .focus_within_ring(1.0, -1.0, theme.accent_line)
        .child(icon(&icons::SEARCH, icons::MEDIUM, theme.muted))
        .child(field);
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
        let option = option(before, &found.label, &found.about, Some(end(found.kind, theme)), theme)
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
    let list = list(540.0).role("listbox").children(options).children(nothing);
    let keys = feet([foot("↑ ↓ to move, Return to open", theme), foot("Esc closes", theme)]);
    // What is found is there at once: it changes with every letter.
    pane(600.0).child(field).child(list.instant_changes()).child(keys)
}
