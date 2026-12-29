//! What there is to find something in in a session: all that the draft says, and all that was said about it.

use rune::{TextEdit, Tx};
use wackchatter_engine::cocreator::Kind;
use wackchatter_engine::session::{FIELDS, Part, Talk};

use super::{Cocreator, Front, Ground, card, field, preset, talk};
use crate::app::App;
use crate::find::{Area, Place, Text, Way};

impl Cocreator {
    /// A field of the draft, and what it is called.
    pub fn field(&mut self, place: &str) -> Option<(&mut TextEdit, String)> {
        self.fields.get_mut(place).map(|edit| (edit, field::key(place)))
    }
}

/// What a part of what was said is called.
pub fn said(line: usize, part: usize) -> String {
    format!("said {line} {part}")
}

impl App {
    /// What of the session there is to look through.
    pub fn session_areas(&self) -> Vec<Area> {
        let Some(session) = self.session() else { return Vec::new() };
        let talk = if self.cocreator.side.open { Area::Side } else { Area::Talk };
        let bench = session.trials.as_ref().is_some_and(|trials| trials.chat.is_some());
        [Area::Draft, talk].into_iter().chain(bench.then_some(Area::Bench)).collect()
    }

    /// Whether this part of the session has room on screen right now.
    pub fn is_on_screen(&self, area: Area) -> bool {
        let Some(session) = self.session() else { return true };
        let ground = Ground::of(session.kind, self.margin.room(self.window.get()).1, self.cocreator.front);
        match area {
            Area::Draft => ground.card > 0.0,
            Area::Talk | Area::Side => ground.talk > 0.0,
            Area::Bench => ground.bench > 0.0,
            _ => true,
        }
    }

    /// Has it be there, in place of another one.
    pub fn bring_area(&mut self, area: Area) {
        if !self.is_on_screen(area) {
            self.cocreator.front = match area {
                Area::Draft => Front::Draft,
                Area::Bench => Front::Bench,
                _ => Front::Talk,
            };
        }
    }

    /// Everything the draft says, in the order it has on the page.
    pub fn say_draft<'a>(&'a self, texts: &mut Vec<Text<'a>>) -> bool {
        let Some(session) = self.session() else { return false };
        let draft = &session.draft;
        let text = |place: String, shows: bool| {
            let (key, says) = field::reads(self, session, &place);
            Text::new(Place::Draft(place), key.filter(|_| shows), says)
        };
        if session.kind == Kind::Preset {
            let open = preset::open(self, session).map(|open| open.id);
            for prompt in draft.prompts() {
                let parts = if prompt.is_filled() { &["name"][..] } else { &["name", "content"] };
                let shows = open == Some(prompt.id);
                texts.extend(parts.iter().map(|part| text(format!("prompt/{}/{part}", prompt.id), shows)));
            }
            return true;
        }
        for (place, _) in FIELDS {
            match place {
                "greetings" => {}
                "first_mes" => {
                    let open = card::open_greeting(self, session);
                    texts.push(text(place.to_owned(), open.is_none()));
                    let others = draft.list("greetings").into_iter();
                    texts.extend(others.map(|id| text(format!("greeting/{id}"), open == Some(id))));
                }
                "tags" => {
                    let tags = draft.list("tags").into_iter();
                    texts.extend(
                        tags.map(|tag| Text::new(Place::Word("tags", tag.to_owned()), Some(card::tag_key(tag)), tag)),
                    );
                }
                "updates" => {
                    let updates = draft.list("updates").into_iter();
                    let parts = updates.flat_map(|id| ["label", "text"].map(|part| format!("update/{id}/{part}")));
                    texts.extend(parts.map(|place| text(place, true)));
                }
                place => texts.push(text(place.to_owned(), true)),
            }
            // The lorebook stands behind these.
            if place == "mes_example" {
                let entries = draft.list("entries").into_iter();
                let parts = entries.flat_map(|id| ["name", "text", "keys"].map(|part| format!("entry/{id}/{part}")));
                texts.extend(parts.map(|place| text(place, true)));
            }
        }
        true
    }

    /// Goes to a place of the draft: opens the block or the greeting it is, and all of a long text.
    pub fn show_in_draft(&mut self, place: &str, tx: &mut Tx) {
        if let Some(id) = preset::block(place) {
            if self.cocreator.shown.as_deref() != Some(id) {
                // To the words, and not to what was changed in it.
                (self.cocreator.block, self.cocreator.shown) = (Some(id.into()), Some(id.to_owned()));
                tx.scroll_center_unless_visible_in(preset::BLOCKS, preset::row_of(id));
            }
            return;
        }
        if place == "first_mes" {
            self.cocreator.greeting = None;
        } else if let Some(id) = place.strip_prefix("greeting/") {
            self.cocreator.greeting = Some(id.into());
        }
        self.cocreator.opened_up.insert(place.into());
    }

    /// Everything that was said, but for what it thought.
    pub fn say_talk<'a>(&'a self, texts: &mut Vec<Text<'a>>) -> bool {
        let Some(session) = self.session() else { return false };
        let place = |row: String, line: usize, part: usize| (Place::Said(row, line, part), Some(said(line, part)));
        for (at, talk) in session.talk.iter().enumerate() {
            let row = || talk::name(self, at);
            match talk {
                Talk::You { line, text, .. } | Talk::Summed { line, text } => {
                    let (place, key) = place(row(), *line, 0);
                    texts.push(Text::new(place, key, &**text));
                }
                Talk::Them(them) => {
                    for (part, says) in them.parts.iter().enumerate() {
                        if let Part::Said(words) = says {
                            let (place, key) = place(row(), them.line, part);
                            texts.push(Text::new(place, key, &**words).marked());
                        }
                    }
                }
            }
        }
        true
    }

    /// Where something that was said is.
    pub fn show_said(&mut self, row: &str, line: usize) -> Way {
        let session = self.session()?;
        let page = talk::page(session);
        if session.talk.iter().any(|talk| matches!(talk, Talk::Summed { line: at, .. } if *at == line)) {
            self.cocreator.unfolded.insert((line, 0));
        }
        Some((page, row.to_owned()))
    }
}
