//! The bench: the preset in use, and whatever has been changed of it without being saved.
//!
//! What isn't saved counts all the same. The next reply is asked for with the preset as it stands
//! here, so that a change can be tried before anybody decides to keep it.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{Value, json};
use wackchatter_library::{Library, Result};
use wackchatter_story::chat::Chat;
use wackchatter_story::draft::{Change, Changes, Draft};
use wackchatter_story::preset::Preset;
use wackchatter_story::prompt::{Fitted, HISTORY};
use wackchatter_story::tokens::Counter;

use crate::cast::Names;
use crate::inspect::{Source, name, source};

/// What there is to see of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bench {
    /// What every preset there is is called, in the order to list them in.
    pub names: Arc<[String]>,
    /// The one in use. `None` when there is none that can be read.
    pub name: Option<Arc<str>>,
    pub draft: Arc<Draft>,
    pub changes: Changes,
    /// What came of the last thing done with it, until something else is.
    pub said: Option<Arc<str>>,
    /// What the next request would take, while somebody wants to know.
    pub weight: Option<Arc<Weight>>,
    /// How many times it was told to do something. Whoever told it knows by this whether all of that is in here.
    pub heard: u64,
}

/// What a request takes, in tokens.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Weight {
    /// Each of the preset's prompts by its id, the ones that aren't sent as well.
    pub prompts: HashMap<String, usize>,
    /// What the request is made of, in the order it is sent. Nothing that takes nothing.
    pub shares: Vec<Share>,
    pub total: usize,
    /// There is a chat on screen, and everything it adds is counted too.
    pub chat: bool,
    /// The most the model can read, where anybody knows.
    pub window: Option<u64>,
    /// The macros nobody knows, each with the name of what it is in.
    pub unknown: Vec<(String, String)>,
}

/// A part of a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Share {
    /// The prompt it comes from. Whatever a chat puts in by itself has none.
    pub prompt: Option<String>,
    pub name: String,
    pub source: Source,
    pub tokens: usize,
}

/// The preset in use, while it is worked on.
#[derive(Clone, Debug)]
pub struct Working {
    pub id: String,
    /// What its file said when it was last read or written.
    text: String,
    file: Preset,
    saved: Draft,
    now: Arc<Draft>,
    preset: Arc<Preset>,
}

impl Working {
    /// Reads a preset. `None` when there is none with this id.
    pub fn read(library: &Library, id: &str) -> Result<Option<Self>> {
        let Some((file, text)) = library.preset_file(id)? else { return Ok(None) };
        let saved = Draft::of_preset(&file);
        let (now, preset) = (Arc::new(saved.clone()), Arc::new(file.clone()));
        Ok(Some(Self { id: id.to_owned(), text, file, saved, now, preset }))
    }

    /// The preset as it stands, which is what replies are asked for with.
    pub fn preset(&self) -> &Arc<Preset> {
        &self.preset
    }

    pub fn draft(&self) -> &Arc<Draft> {
        &self.now
    }

    pub fn changes(&self) -> Changes {
        self.now.since(&self.saved)
    }

    pub fn is_saved(&self) -> bool {
        *self.now == self.saved
    }

    /// Changes something, and says whether it made a difference. It is given the draft as it stands,
    /// and as it was saved.
    pub fn change(&mut self, change: impl FnOnce(&mut Draft, &Draft)) -> bool {
        let mut now = (*self.now).clone();
        change(&mut now, &self.saved);
        if now == *self.now {
            return false;
        }
        self.put(now);
        true
    }

    fn put(&mut self, now: Draft) {
        self.preset = Arc::new(now.onto_preset(&self.file));
        self.now = Arc::new(now);
    }

    /// Has it as it was saved, by whoever saved it last.
    pub fn revert(&mut self, library: &Library) -> Result<()> {
        self.put(self.saved.clone());
        self.catch_up(library).map(|_| ())
    }

    /// Writes it down. `false` when somebody else has written to the file since it was read. Then
    /// nothing is written, and what they did is here now, underneath what isn't saved.
    pub fn save(&mut self, library: &Library) -> Result<bool> {
        let Some(text) = library.save_preset(&self.id, &self.preset, &self.text)? else {
            self.catch_up(library)?;
            return Ok(false);
        };
        (self.text, self.file, self.saved) = (text, (*self.preset).clone(), (*self.now).clone());
        Ok(true)
    }

    /// Reads the file again if somebody else has written to it, and keeps what isn't saved. Says
    /// whether there was anything new.
    pub fn catch_up(&mut self, library: &Library) -> Result<bool> {
        let Some((file, text)) = library.preset_file(&self.id)? else { return Ok(false) };
        if text == self.text {
            return Ok(false);
        }
        let unsaved = self.saved.differences(&self.now);
        self.saved = Draft::of_preset(&file);
        (self.file, self.text) = (file, text);
        self.put(with(&self.saved, &unsaved));
        Ok(true)
    }

    /// What isn't saved, to be picked up again another day. `null` when everything is.
    pub fn unsaved(&self) -> Value {
        let changes = self.saved.differences(&self.now);
        if changes.is_empty() { Value::Null } else { json!({ "id": self.id, "changes": changes }) }
    }

    /// Goes on from what [`Self::unsaved`] said, if that was about this preset.
    pub fn resume(&mut self, unsaved: &Value) {
        let changes = unsaved.get("changes").cloned().map(serde_json::from_value::<Vec<Change>>);
        if unsaved.get("id").and_then(Value::as_str) == Some(&self.id)
            && let Some(Ok(changes)) = changes
        {
            self.put(with(&self.saved, &changes));
        }
    }
}

/// A draft with changes made to it that were made to another state of it. Where the two can't be
/// brought together, the changes win.
fn with(draft: &Draft, changes: &[Change]) -> Draft {
    let mut draft = draft.clone();
    changes.iter().for_each(|change| draft.insist(change));
    draft
}

impl Weight {
    /// Weighs the preset by itself, for when there is no chat.
    pub(crate) fn alone(draft: &Draft, window: Option<u64>, counter: &Counter) -> Self {
        let mut weight = Self { window, ..Self::default() };
        weight.prompts = own(draft, counter);
        for prompt in draft.prompts().filter(|prompt| prompt.on && !prompt.is_notes()) {
            let tokens = weight.prompts.get(prompt.id).copied().unwrap_or(0);
            weight.add(Some(prompt.id), prompt.name, source(&[prompt.id.to_owned()]), tokens);
        }
        weight.total = weight.shares.iter().map(|share| share.tokens).sum();
        weight
    }

    /// Weighs what a chat's next request would be.
    pub(crate) fn of(
        draft: &Draft,
        chat: &Chat,
        fitted: &Fitted,
        names: &Names,
        window: Option<u64>,
        counter: &Counter,
    ) -> Self {
        let Fitted { prompt, lore, .. } = fitted;
        let mut weight = Self { window, chat: true, total: prompt.tokens, ..Self::default() };
        weight.prompts = own(draft, counter);
        weight.prompts.extend(prompt.parts.iter().map(|(part, tokens)| (part.clone(), *tokens)));

        // What a chat puts in by itself goes in near its end, so it is listed before the chat.
        let between: Vec<(&str, usize)> = {
            let part = |part: &'static str| (part, prompt.parts.get(part).copied().unwrap_or(0));
            let depths = lore.depths.iter().map(|at| counter.text(&at.text) + 4).sum();
            vec![part("summary"), part("memories"), part("authorNote"), ("worldInfoDepth", depths), part("guides")]
        };
        let mut said = false;
        for prompt in draft.prompts().filter(|prompt| prompt.on && !prompt.is_notes()) {
            if prompt.id == HISTORY {
                said = true;
                weight.add_all(&between, names);
            }
            // One that only goes with other kinds of replies takes nothing here.
            let tokens = fitted.prompt.parts.get(prompt.id).copied().unwrap_or(0);
            weight.add(Some(prompt.id), prompt.name, source(&[prompt.id.to_owned()]), tokens);
        }
        if !said {
            weight.add_all(&between, names);
        }

        for warning in &prompt.warnings {
            let at = warning.source.split(':').collect::<Vec<_>>();
            let place = match &*at {
                ["prompt", id, ..] => name(&[(*id).to_owned()], names),
                ["guide", ..] => name(&["guides".to_owned()], names),
                [id] if chat.messages.iter().any(|message| message.id == *id) => "a message".to_owned(),
                _ => name(std::slice::from_ref(&warning.source), names),
            };
            let unknown = (warning.text.clone(), place);
            if !weight.unknown.contains(&unknown) {
                weight.unknown.push(unknown);
            }
        }
        weight
    }

    fn add(&mut self, prompt: Option<&str>, name: &str, source: Source, tokens: usize) {
        if tokens > 0 {
            let (prompt, name) = (prompt.map(str::to_owned), name.to_owned());
            self.shares.push(Share { prompt, name, source, tokens });
        }
    }

    fn add_all(&mut self, parts: &[(&str, usize)], names: &Names) {
        for (part, tokens) in parts {
            let part = [(*part).to_owned()];
            self.add(None, &name(&part, names), source(&part), *tokens);
        }
    }
}

/// What each prompt's own words take. The ones the app fills in have none.
fn own(draft: &Draft, counter: &Counter) -> HashMap<String, usize> {
    let sent = draft.prompts().filter(|prompt| !prompt.is_notes() && !prompt.is_filled());
    sent.map(|prompt| (prompt.id.to_owned(), counter.text(prompt.content))).collect()
}
