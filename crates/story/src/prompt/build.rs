//! Putting a prompt together: SillyTavern's rules, which every preset takes for granted.
//!
//! - The preset's prompts go in the order it has them, those that are switched on.
//! - Macros are filled in one prompt and one message at a time, as each is used. A `{{setvar}}` is
//!   there for whatever comes after it.
//! - A prompt with a depth goes in among the messages, that many from the end. At one depth the
//!   higher order goes nearer the end, and with the same order the system goes after you and you
//!   after the character.
//! - A card's own main prompt and last instructions take the place of the preset's, unless the
//!   prompt forbids it.
//!
//! What doesn't fit is left out from the oldest end. 3.3 took the number in the preset for how much
//! fits. Here the caller says, from what the model can really read ([`super::fit`]).

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regress::Regex;
use serde_json::{Map, Value};

use super::parts::{Guidance, Guide, Memory, Note, PersonaPlace, Place};
use super::stable::start;
use super::{HISTORY, Injection, Message, Role};
use crate::chat;
use crate::js;
use crate::lore::Lore;
use crate::macros::{Extra, Runtime, Variables, Warning, substitute, substitute_with};
use crate::preset::Preset;
use crate::random::Random;
use crate::regex::{self, At, Macros, On, Patterns, Script, placement};
use crate::scene::Scene;
use crate::tokens::{Counter, REPLY};

/// What a reply is asked for as. A preset can have prompts that only go with some of these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    #[default]
    Send,
    /// Another take on the last reply.
    Swipe,
    /// The last reply again, in its place.
    Regenerate,
    /// More of the last reply.
    Continue,
    /// The next message, written as you.
    Impersonate,
}

impl Kind {
    /// What a preset calls it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Send => "normal",
            Self::Swipe => "swipe",
            Self::Regenerate => "regenerate",
            Self::Continue => "continue",
            Self::Impersonate => "impersonate",
        }
    }

    /// The messages a reply of this kind goes on from, and what it is really asked for as. `None`
    /// where there is no reply to take again or to carry on.
    pub fn from(self, messages: &[chat::Message]) -> Option<(Self, &[chat::Message])> {
        let reply = messages.last().is_some_and(|last| !last.yours);
        match self {
            Self::Send | Self::Impersonate => Some((self, messages)),
            // The last try came to nothing, or its reply was deleted.
            Self::Regenerate if !messages.is_empty() && !reply => Some((Self::Send, messages)),
            _ if !reply => None,
            Self::Continue => Some((self, messages)),
            Self::Swipe | Self::Regenerate => Some((self, &messages[..messages.len() - 1])),
        }
    }
}

/// What a prompt is made from.
#[derive(Clone, Debug)]
pub struct Parts<'a> {
    pub kind: Kind,
    pub preset: &'a Preset,
    /// Who is in the chat, and what they are.
    pub scene: &'a Scene,
    /// The chat as far as the reply goes on from it, oldest first. A reply that is asked for again
    /// isn't in it.
    pub messages: &'a [chat::Message],
    pub persona: PersonaPlace,
    pub note: Note,
    pub memory: Option<Memory>,
    pub guides: Vec<Guide>,
    /// What was typed to steer this one reply.
    pub steer: String,
    pub guidance: Guidance,
    pub scripts: &'a [Script],
}

/// A prompt, ready to be sent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Prompt {
    pub messages: Vec<Message>,
    /// What it takes in all, the start of the reply included.
    pub tokens: usize,
    /// What each part of it takes, by the preset's name for the part.
    pub parts: BTreeMap<String, usize>,
    /// How many of the oldest messages were left out.
    pub dropped: usize,
    /// Something was left out for want of room: messages, or examples.
    pub short: bool,
    pub warnings: Vec<Warning>,
    /// The variables its macros left behind, where they changed any. They count from when the
    /// prompt is sent.
    pub local: Option<Variables>,
    pub global: Option<Variables>,
}

/// One place in the prompt.
enum Slot {
    Text(Message),
    Examples,
    History,
}

/// Something that goes in among the messages, and what it was made from.
struct Aside {
    at: Injection,
    from: Vec<String>,
}

const NEW_CHAT: &str = "[Start a new Chat]";
const NEW_EXAMPLE: &str = "[Example Chat]";
const NUDGE: &str = "[Continue your last message without repeating its original content.]";
const IMPERSONATE: &str = "[Write your next reply from the point of view of {{user}}, using the chat history so far as a guideline for the writing style of {{user}}. Don't write as {{char}} or system. Don't describe actions of {{char}}.]";

/// Where a prompt with a depth goes when it doesn't say, and how it ranks there.
const DEPTH: i64 = 4;
const ORDER: f64 = 100.0;

struct Build<'a> {
    parts: &'a Parts<'a>,
    counter: &'a Counter,
    runtime: Runtime,
    sizes: BTreeMap<String, usize>,
    slots: Vec<Slot>,
    /// Where the messages go, once the preset has said.
    history: Option<usize>,
    asides: Vec<Aside>,
}

/// Puts a prompt together in no more than `room` tokens. Without a `room`, everything goes in.
///
/// The newest message always does. A prompt without it would be a reply to nothing, and it is for
/// the model's maker to say that it is too long.
pub fn build(parts: &Parts, lore: &Lore, room: Option<usize>, counter: &Counter) -> Prompt {
    // `{{lastMessage}}` is about these messages, whatever the scene was made for.
    let mut scene = parts.scene.clone();
    scene.remember(parts.messages);
    let parts = Parts { scene: &scene, ..parts.clone() };
    let mut build = Build {
        parts: &parts,
        counter,
        runtime: Runtime::new(scene.local.clone(), scene.global.clone(), scene.now, Random::new()),
        sizes: BTreeMap::new(),
        slots: Vec::new(),
        history: None,
        asides: Vec::new(),
    };
    let last = build.impersonation();
    build.walk(lore);
    build.beside(lore);
    let frame = build.frame(last);
    build.finish(&frame, room)
}

/// The app's own words around the messages, filled in.
struct Frame {
    /// In front of the first message.
    opening: Option<Message>,
    nudge: Option<Message>,
    /// Said for you, when the last word is the character's.
    empty: Option<Message>,
    /// After everything else.
    last: Option<Message>,
    asides: Vec<Aside>,
}

fn message(role: Role, text: impl Into<String>, from: &str) -> Message {
    Message { role, text: text.into(), name: None, from: vec![from.to_owned()] }
}

fn blank(text: &str) -> bool {
    js::trim(text).is_empty()
}

impl Build<'_> {
    fn fill(&mut self, text: &str, source: &str) -> String {
        let scene = self.parts.scene;
        // Most messages have none.
        if !text.contains("{{") && !text.contains('<') {
            return text.to_owned();
        }
        substitute(text, &scene.environment, &scene.seed, &mut self.runtime, source)
    }

    /// [`Self::fill`], with one more macro that only this text knows.
    fn fill_with(&mut self, text: &str, source: &str, name: &str, extra: Extra) -> String {
        let scene = self.parts.scene;
        substitute(text, &scene.environment.with(name, extra), &scene.seed, &mut self.runtime, source)
    }

    /// Notes down what a part takes.
    fn weigh(&mut self, part: &str, message: &Message) {
        self.sizes.insert(part.to_owned(), self.counter.message(message));
    }

    /// The preset's own words for something, or SillyTavern's. A box somebody emptied is empty.
    fn words(&self, key: &str, otherwise: &'static str) -> String {
        self.parts.preset.get(key).and_then(Value::as_str).unwrap_or(otherwise).to_owned()
    }

    fn impersonation(&mut self) -> Option<Message> {
        if self.parts.kind != Kind::Impersonate {
            return None;
        }
        let words = self.words("impersonation_prompt", IMPERSONATE);
        let words = self.fill(&words, "impersonate");
        let last = (!blank(&words)).then(|| message(Role::System, words, "impersonate"))?;
        self.weigh("impersonate", &last);
        Some(last)
    }

    /// Goes through the preset's prompts, in its order.
    fn walk(&mut self, lore: &Lore) {
        let parts = self.parts;
        let prompts: Vec<(&Map<String, Value>, &str)> = parts
            .preset
            .prompts()
            .filter_map(|(prompt, on)| {
                let id = prompt.get("identifier")?.as_str()?;
                // Notes for people. Not even their macros count.
                if prompt.get("role").and_then(Value::as_str) == Some("documentation") {
                    self.sizes.insert(id.to_owned(), 0);
                    return None;
                }
                (on && goes_with(prompt, parts.kind)).then_some((prompt, id))
            })
            .collect();
        let has = |wanted: &str| prompts.iter().any(|(_, id)| *id == wanted);
        let mut note = self.note();
        let mut memory = parts.memory.clone().filter(|memory| matches!(memory.place, Place::Before | Place::After));

        for (prompt, id) in &prompts {
            let id = *id;
            let depth = (prompt.get("injection_position").and_then(Value::as_f64) == Some(1.0)).then(|| {
                let depth = prompt.get("injection_depth").and_then(Value::as_f64).map_or(DEPTH, |n| n.ceil() as i64);
                (depth, prompt.get("injection_order").and_then(Value::as_f64).unwrap_or(ORDER))
            });
            if id == "scenario" && depth.is_none() && note.as_ref().is_some_and(|note| note.place == Place::Before) {
                self.put_note(&mut note, None);
            }
            if id == HISTORY {
                if !has("scenario") {
                    self.put_note(&mut note, None);
                }
                if !has("main") {
                    self.put_memory(&mut memory, None);
                }
                self.history = Some(self.slots.len());
                self.slots.push(Slot::History);
                continue;
            }
            if id == "dialogueExamples" {
                self.slots.push(Slot::Examples);
                continue;
            }

            let text = self.text_of(prompt, id, lore);
            if blank(&text) {
                // Nothing to go beside, so in front of the messages.
                match id {
                    "scenario" => self.put_note(&mut note, self.history),
                    "main" => self.put_memory(&mut memory, self.history),
                    _ => {}
                }
                continue;
            }
            let role = prompt.get("role").and_then(Value::as_str).and_then(Role::read).unwrap_or(Role::System);
            let said = message(role, text, id);
            self.weigh(id, &said);

            if let Some((depth, order)) = depth {
                let text = said.text;
                self.asides.push(Aside { at: Injection { depth, order, role, text }, from: said.from });
                // What belongs beside it follows it there.
                let beside = match id {
                    "main" => memory.take().and_then(|memory| Some((memory.place, self.remember(&memory)?))),
                    "scenario" => note.take().and_then(|note| Some((note.place, self.noted(&note)?))),
                    _ => None,
                };
                if let Some((place, said)) = beside {
                    let order = if place == Place::Before { order - 1.0 } else { order + 1.0 };
                    let at = Injection { depth, order, role: said.role, text: said.text };
                    self.asides.push(Aside { at, from: said.from });
                }
                continue;
            }

            if id == "main" && memory.as_ref().is_some_and(|memory| memory.place == Place::Before) {
                self.put_memory(&mut memory, None);
            }
            self.slots.push(Slot::Text(said));
            match id {
                "main" => self.put_memory(&mut memory, None),
                "scenario" => self.put_note(&mut note, None),
                _ => {}
            }
        }
        self.put_note(&mut note, None);
        self.put_memory(&mut memory, self.history);
    }

    /// What a prompt says, with a card's own words where it has some.
    fn text_of(&mut self, prompt: &Map<String, Value>, id: &str, lore: &Lore) -> String {
        let scene = self.parts.scene;
        let own = prompt.get("content").and_then(Value::as_str).unwrap_or_default();
        let theirs = match id {
            "main" => &scene.environment.character_prompt,
            "jailbreak" => &scene.environment.character_post_history,
            _ => "",
        };
        if !theirs.is_empty() && !prompt.get("forbid_overrides").is_some_and(js::truthy) {
            // The card can still use the preset's, once.
            let original = self.fill(own, &format!("prompt:{id}:original"));
            return self.fill_with(theirs, &format!("prompt:{id}:override"), "original", Extra::Once(original));
        }
        let source = format!("prompt:{id}");
        if !prompt.get("marker").is_some_and(js::truthy) {
            return self.fill(own, &source);
        }
        // SillyTavern leaves out the words around something that isn't there. An empty box for
        // them means none, not that the thing itself goes.
        let around = |key, text: &str, plain: &'static str| {
            let words = self.words(key, plain);
            if text.is_empty() || blank(&words) { text.to_owned() } else { words }
        };
        let text = match id {
            "charDescription" => scene.environment.description.clone(),
            "charPersonality" => around("personality_format", &scene.environment.personality, "{{personality}}"),
            "scenario" => around("scenario_format", &scene.environment.scenario, "{{scenario}}"),
            "personaDescription" if self.parts.persona == PersonaPlace::Prompt => scene.environment.persona.clone(),
            "worldInfoBefore" => around("wi_format", &lore.before, "{0}").replacen("{0}", &lore.before, 1),
            "worldInfoAfter" => around("wi_format", &lore.after, "{0}").replacen("{0}", &lore.after, 1),
            _ => String::new(),
        };
        self.fill(&text, &source)
    }

    /// The author's note, when it is due and goes beside the scenario.
    fn note(&self) -> Option<Note> {
        let parts = self.parts;
        let text = parts.note.says(parts.messages, parts.persona, &parts.scene.environment.persona);
        let beside = matches!(parts.note.place, Place::Before | Place::After);
        (beside && !text.is_empty()).then(|| Note { text, ..parts.note.clone() })
    }

    fn noted(&mut self, note: &Note) -> Option<Message> {
        let text = self.fill(&note.text, "authorNote");
        self.said(note.role, text, "authorNote")
    }

    fn remember(&mut self, memory: &Memory) -> Option<Message> {
        let text = self.fill_with(&memory.template, memory.name, memory.name, Extra::Always(memory.text.clone()));
        self.said(memory.role, text, memory.name)
    }

    /// A message of one part, unless it came out empty.
    fn said(&mut self, role: Role, text: String, part: &str) -> Option<Message> {
        let said = (!blank(&text)).then(|| message(role, text, part))?;
        self.weigh(part, &said);
        Some(said)
    }

    /// Puts the note in its place, once: at the end so far, or `at` a slot.
    fn put_note(&mut self, note: &mut Option<Note>, at: Option<usize>) {
        if let Some(said) = note.take().and_then(|note| self.noted(&note)) {
            self.slots.insert(at.unwrap_or(self.slots.len()), Slot::Text(said));
        }
    }

    fn put_memory(&mut self, memory: &mut Option<Memory>, at: Option<usize>) {
        if let Some(said) = memory.take().and_then(|memory| self.remember(&memory)) {
            self.slots.insert(at.unwrap_or(self.slots.len()), Slot::Text(said));
        }
    }

    /// Everything that goes in among the messages without being one of the preset's prompts. The
    /// order is how those at one place are read: lore first, and what was typed for this reply last.
    fn beside(&mut self, lore: &Lore) {
        let parts = self.parts;
        for at in &lore.depths {
            let text = self.fill(&at.text, "worldInfoDepth");
            if !blank(&text) {
                self.asides.push(Aside { at: Injection { text, ..at.clone() }, from: vec!["worldInfoDepth".into()] });
            }
        }
        if let PersonaPlace::Depth(depth, role) = parts.persona {
            let text = self.fill(&parts.scene.environment.persona, "personaDescription");
            let said = (!blank(&text)).then(|| message(role, text, "personaDescription"));
            self.aside(depth, said);
        }
        if let Place::Depth(depth) = parts.note.place {
            let text = parts.note.says(parts.messages, parts.persona, &parts.scene.environment.persona);
            let said = self.noted(&Note { text, ..parts.note.clone() });
            self.aside(depth, said);
        }
        if let Some(memory) = &parts.memory
            && let Place::Depth(depth) = memory.place
        {
            let said = self.remember(memory);
            self.aside(depth, said);
        }
        let mut guides = 0;
        for guide in &parts.guides {
            let text = self.fill(&guide.text, &format!("guide:{}", guide.id));
            let said = self.said(parts.guidance.guide_role, text, "guides");
            guides += said.as_ref().map_or(0, |said| self.counter.message(said));
            self.aside(parts.guidance.guide_depth, said);
        }
        if guides > 0 {
            self.sizes.insert("guides".into(), guides);
        }
        if !blank(&parts.steer) {
            let input = Extra::Always(parts.steer.clone());
            let text = self.fill_with(&parts.guidance.template, "guidance", "input", input);
            let said = self.said(parts.guidance.role, text, "guidance");
            self.aside(parts.guidance.depth, said);
        }
    }

    fn aside(&mut self, depth: i64, said: Option<Message>) {
        if let Some(Message { role, text, from, .. }) = said {
            self.asides.push(Aside { at: Injection { depth, order: ORDER, role, text }, from });
        }
    }

    fn frame(&mut self, last: Option<Message>) -> Frame {
        let opening =
            if self.history.is_some() { self.own("new_chat_prompt", NEW_CHAT, "newChatPrompt") } else { None };
        let nudged = self.parts.kind == Kind::Continue && !prefills(self.parts.preset);
        let nudge = if nudged { self.own("continue_nudge_prompt", NUDGE, "continueNudge") } else { None };
        let empty = self.own("send_if_empty", "", "sendIfEmpty").map(|said| Message { role: Role::User, ..said });
        Frame { opening, nudge, empty, last, asides: joined(std::mem::take(&mut self.asides)) }
    }

    /// A line of the preset's own, unless its box is empty.
    fn own(&mut self, key: &str, otherwise: &'static str, from: &str) -> Option<Message> {
        let words = self.words(key, otherwise);
        let words = self.fill(&words, from);
        (!blank(&words)).then(|| message(Role::System, words, from))
    }
}

/// Whether a prompt goes with this kind of reply. One that names none goes with all of them.
fn goes_with(prompt: &Map<String, Value>, kind: Kind) -> bool {
    let kinds = prompt.get("injection_trigger").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    kinds.is_empty() || kinds.iter().any(|named| named.as_str() == Some(kind.name()))
}

/// Whether a reply is carried on by putting it last, for the model to go on from. The other way is
/// to ask for it in words.
fn prefills(preset: &Preset) -> bool {
    preset.get("continue_prefill").is_some_and(js::truthy)
}

/// Joins what goes to the same place in the same voice, and puts all of it in the order it is read.
fn joined(asides: Vec<Aside>) -> Vec<Aside> {
    let mut places: Vec<Aside> = Vec::new();
    for aside in asides {
        let at = &aside.at;
        let same =
            |other: &&mut Aside| (other.at.depth, other.at.order, other.at.role) == (at.depth, at.order, at.role);
        match places.iter_mut().find(same) {
            Some(place) => {
                place.at.text = format!("{}\n{}", place.at.text, at.text);
                add_from(&mut place.from, &aside.from);
            }
            None => places.push(aside),
        }
    }
    let rank = |role| match role {
        Role::Assistant => 0,
        Role::User => 1,
        Role::System => 2,
    };
    places.sort_by(|a, b| {
        let depth = a.at.depth.cmp(&b.at.depth);
        depth.then(a.at.order.total_cmp(&b.at.order)).then(rank(a.at.role).cmp(&rank(b.at.role)))
    });
    places
}

fn add_from(from: &mut Vec<String>, more: &[String]) {
    for part in more {
        if !from.contains(part) {
            from.push(part.clone());
        }
    }
}

impl Frame {
    /// The messages with everything that goes in among them.
    fn chat(&self, history: &[Message]) -> Vec<Message> {
        let mut chat = history.to_vec();
        for place in self.asides.chunk_by(|a, b| a.at.depth == b.at.depth) {
            // Counted in the chat itself, not in what has been put into it so far.
            let at = (history.len() as i64 - place[0].at.depth).clamp(0, chat.len() as i64) as usize;
            let said = place.iter().map(|aside| Message {
                role: aside.at.role,
                text: aside.at.text.clone(),
                name: None,
                from: aside.from.clone(),
            });
            chat.splice(at..at, said);
        }
        chat
    }

    /// Whether the last word before the reply is the character's.
    fn ends_with_a_reply(&self, history: &[Message]) -> bool {
        let last = self.chat(history).pop();
        last.or_else(|| self.opening.clone()).is_some_and(|last| last.role == Role::Assistant)
    }
}

impl Build<'_> {
    /// The messages exactly as they would be sent.
    fn lay_out(&self, frame: &Frame, examples: &[Message], history: &[Message], empty: bool) -> Vec<Message> {
        let mut out = Vec::with_capacity(self.slots.len() + examples.len() + history.len() + frame.asides.len() + 4);
        for slot in &self.slots {
            match slot {
                Slot::Text(said) => out.push(said.clone()),
                Slot::Examples => out.extend_from_slice(examples),
                Slot::History => {
                    out.extend(frame.opening.clone());
                    out.extend(frame.chat(history));
                    if empty {
                        out.extend(frame.empty.clone());
                    }
                }
            }
        }
        if self.history.is_none() {
            out.extend(frame.chat(&[]));
        }
        if self.parts.kind == Kind::Continue {
            self.carry_on(frame, &mut out);
        }
        if self.parts.preset.get("squash_system_messages").is_some_and(js::truthy) {
            out = squashed(out);
        }
        out.extend(frame.last.clone());
        out
    }

    /// Asks for more of the last reply: in words, or by putting it last so that the model goes on
    /// where it stops.
    fn carry_on(&self, frame: &Frame, out: &mut Vec<Message>) {
        if !prefills(self.parts.preset) {
            let started = |message: &chat::Message| !message.yours && !message.hidden && !blank(message.text());
            if self.parts.messages.iter().any(started) {
                out.extend(frame.nudge.clone());
            }
            return;
        }
        // The chat's own last reply. A preset can have words of the character's after it, and
        // carrying those on would leave the reply where it is.
        let reply = |message: &Message| message.role == Role::Assistant && message.is_history();
        if let Some(at) = out.iter().rposition(reply) {
            let mut reply = out.remove(at);
            reply.text += &self.words("continue_postfix", " ");
            out.push(reply);
        }
    }

    fn finish(mut self, frame: &Frame, room: Option<usize>) -> Prompt {
        let weigh = |messages: &[Message]| messages.iter().map(|message| self.counter.message(message)).sum::<usize>();
        let fits = |tokens| room.is_none_or(|room| tokens <= room);
        let fixed = self.counter.request(&self.lay_out(frame, &[], &[], false));
        let asides: Vec<Message> = frame.chat(&[]);
        if !asides.is_empty() {
            self.sizes.insert("worldInfoDepth".into(), weigh(&asides));
        }

        let mut tokens = fixed;
        let mut short = !fits(fixed);
        let mut examples = Vec::new();
        if self.slots.iter().any(|slot| matches!(slot, Slot::Examples)) {
            for block in self.examples() {
                let cost = weigh(&block);
                if !fits(tokens + cost) {
                    short = true;
                    break;
                }
                tokens += cost;
                examples.extend(block);
            }
            self.sizes.insert("dialogueExamples".into(), tokens - fixed);
        }

        let mut history = History::default();
        if self.history.is_some() {
            history = self.pack(room, tokens);
            tokens += weigh(&history.messages);
        }
        let empty = frame.empty.as_ref().filter(|_| self.history.is_some()).map(|said| self.counter.message(said));
        let empty = empty.filter(|cost| fits(tokens + cost) && frame.ends_with_a_reply(&history.messages));

        // What was added up so far takes the messages one by one. Joined, or with others between
        // them, they can take a little more, and then the oldest make way.
        let mut messages = self.lay_out(frame, &examples, &history.messages, empty.is_some());
        let mut tokens = self.counter.request(&messages);
        while !fits(tokens) && history.messages.len() > 1 {
            history.messages.remove(0);
            history.dropped += 1;
            messages = self.lay_out(frame, &examples, &history.messages, empty.is_some());
            tokens = self.counter.request(&messages);
        }

        let opening = frame.opening.as_ref().map_or(0, |said| self.counter.message(said));
        self.sizes.insert(HISTORY.into(), weigh(&history.messages) + opening);
        if let Some(cost) = empty {
            self.sizes.insert("emptyUserMessageReplacement".into(), cost);
        }
        self.sizes.insert("replyPriming".into(), REPLY);
        let Runtime { local, global, local_changed, global_changed, warnings, .. } = self.runtime;
        Prompt {
            messages,
            tokens,
            parts: self.sizes,
            dropped: history.dropped,
            short: short || history.dropped > 0 || !fits(tokens),
            warnings,
            local: local_changed.then_some(local),
            global: global_changed.then_some(global),
        }
    }

    /// The card's example messages, block by block, each with the preset's line in front.
    fn examples(&mut self) -> Vec<Vec<Message>> {
        let raw = self.parts.scene.environment.example_messages.clone();
        let mut blocks: Vec<Vec<Message>> = Vec::new();
        for block in example_blocks(&raw) {
            let mut messages = Vec::new();
            for (yours, text) in block {
                let text = self.fill(text, "dialogueExamples");
                if !text.is_empty() {
                    let name = if yours { "example_user" } else { "example_assistant" };
                    messages.push(Message {
                        name: Some(name.to_owned()),
                        ..message(Role::System, text, "dialogueExamples")
                    });
                }
            }
            if !messages.is_empty() {
                blocks.push(messages);
            }
        }
        if let Some(line) = self.own("new_example_chat_prompt", NEW_EXAMPLE, "newExampleChatPrompt") {
            let line = Message { from: vec!["dialogueExamples".into()], ..line };
            blocks.iter_mut().for_each(|block| block.insert(0, line.clone()));
        }
        blocks
    }

    /// The messages that fit, from the newest back.
    fn pack(&mut self, room: Option<usize>, used: usize) -> History {
        let parts = self.parts;
        let visible: Vec<&chat::Message> = parts.messages.iter().filter(|message| !message.hidden).collect();

        // Over all of it, whether it fits or not: a script for the last three messages means those.
        let depths = regex::depths(visible.iter().map(|m| (false, m.text())), parts.kind == Kind::Continue);
        let scripts: Vec<Script> =
            parts.scripts.iter().filter(|script| script.prompt_only && !script.disabled).cloned().collect();
        let mut patterns = Patterns::default();
        let free = room.map(|room| room as i64 - used as i64);
        let mut used = used;
        let mut packed: Vec<(usize, Message)> = Vec::new();
        let mut dropped = 0;
        for (i, said) in visible.iter().enumerate().rev() {
            let mut text = self.fill(said.text(), &format!("message:{}", said.id));
            if !scripts.is_empty() {
                // After the macros, so that a pattern meets what the model will read.
                let placement = if said.yours { placement::USER } else { placement::CHARACTER };
                let at = At { on: On::Prompt, placement, depth: depths[i] };
                text = regex::apply(&text, &scripts, at, &mut InPrompt(self), &mut patterns);
            }
            // Looked at only now: a script can hide a message by leaving nothing of it.
            if blank(&text) {
                continue;
            }
            let mut message = message(if said.yours { Role::User } else { Role::Assistant }, text, HISTORY);
            if parts.preset.names_in_text() {
                message.text = format!("{}: {}", said.name, message.text);
            } else if parts.preset.names_beside() {
                message.name = name_beside(&said.name);
            }
            let cost = self.counter.message(&message);
            if !packed.is_empty() && room.is_some_and(|room| used + cost > room) {
                dropped = i + 1;
                break;
            }
            used += cost;
            packed.push((i, message));
        }
        packed.reverse();

        if dropped > 0
            && let (Some(room), Some(free)) = (room, free)
        {
            // Never past your own last message that fits, or a reply would answer nothing.
            let last = packed.iter().rfind(|(i, _)| visible[*i].yours).or(packed.last()).map_or(0, |(i, _)| *i);
            dropped = start(&visible, dropped, last, room, free);
            packed.retain(|(i, _)| *i >= dropped);
        }
        History { messages: packed.into_iter().map(|(_, message)| message).collect(), dropped }
    }
}

#[derive(Default)]
struct History {
    messages: Vec<Message>,
    /// How many of the oldest aren't in it.
    dropped: usize,
}

/// A name in the characters the format allows for one, and no more of them.
fn name_beside(name: &str) -> Option<String> {
    let units = name.encode_utf16().map(|unit| match u8::try_from(unit) {
        Ok(byte) if byte.is_ascii_alphanumeric() => char::from(byte),
        _ => '_',
    });
    Some(units.take(64).collect::<String>()).filter(|name| !name.is_empty())
}

/// Macros in a script that runs on the prompt. A `{{setvar}}` in one really sets the variable, as
/// everywhere else in a prompt.
struct InPrompt<'b, 'a>(&'b mut Build<'a>);

impl Macros for InPrompt<'_, '_> {
    fn expand(&mut self, text: &str, source: &str) -> String {
        self.0.fill(text, source)
    }

    fn expand_escaped(&mut self, text: &str, source: &str) -> String {
        let scene = self.0.parts.scene;
        let runtime = &mut self.0.runtime;
        substitute_with(text, &scene.environment, &scene.seed, runtime, source, Some(&regex::escape))
    }
}

/// Splits a card's example messages at every `<START>`, and each block where a line begins with
/// `{{user}}:` or `{{char}}:`. Lines before the first of those belong to nobody and are left out.
fn example_blocks(raw: &str) -> Vec<Vec<(bool, &str)>> {
    static START: LazyLock<Regex> = LazyLock::new(|| Regex::with_flags("<START>", "i").expect("a pattern of our own"));
    static SPEAKER: LazyLock<Regex> = LazyLock::new(|| {
        let pattern = r"^\s*(?:\{\{(user|char)\}\}|<(user|bot|char)>)\s*:";
        Regex::with_flags(pattern, "im").expect("a pattern of our own")
    });
    let mut out = Vec::new();
    let mut from = 0;
    let ends = START.find_iter(raw).map(|found| found.range()).chain(std::iter::once(raw.len()..raw.len()));
    for end in ends {
        let block = js::trim(&raw[from..end.start]);
        from = end.end;
        let lines: Vec<_> = SPEAKER
            .find_iter(block)
            .map(|found| {
                let who = found.group(1).or_else(|| found.group(2)).map_or("", |who| &block[who]);
                (found.start(), found.end(), who.eq_ignore_ascii_case("user"))
            })
            .collect();
        let ends = lines.iter().skip(1).map(|(start, ..)| *start).chain([block.len()]);
        out.push(lines.iter().zip(ends).map(|((_, from, yours), to)| (*yours, js::trim(&block[*from..to]))).collect());
    }
    out
}

/// Joins system messages that follow each other, for a preset that asks for it. A name between two
/// keeps them apart.
fn squashed(messages: Vec<Message>) -> Vec<Message> {
    let mut out: Vec<Message> = Vec::new();
    for message in messages {
        let plain = |message: &Message| message.role == Role::System && message.name.is_none();
        if message.role == Role::System && blank(&message.text) {
            continue;
        }
        match out.last_mut() {
            Some(last) if plain(last) && plain(&message) => {
                last.text = format!("{}\n{}", last.text, message.text);
                add_from(&mut last.from, &message.from);
            }
            _ => out.push(message),
        }
    }
    out
}

#[cfg(test)]
mod tests;
