//! Writing down what happened in a chat: the classic summary, and "Previously on…".

use std::sync::Arc;

use serde_json::json;
use wackchatter_library::{self as library, Job};
use wackchatter_story::chat::{Chat, Message};
use wackchatter_story::js;
use wackchatter_story::memory::{self, Cast as Pair, Coverage, HIDER, Settings, Summary, Tick, to_hide};
use wackchatter_story::preset::Preset;
use wackchatter_story::prompt;
use wackchatter_story::recap;
use wackchatter_story::scene::SOMEBODY;
use wackcore::Keep;

use super::errands::{Away, What};
use super::{Service, now};
use crate::cast::Cast;
use crate::memory::{Covers, Kind, Memory, Recap, Recollection, Remembered, Run};
use crate::model::{Ask, Model};
use crate::open::{Open, Rows};
use crate::reply::Errand;

/// What can be done with the memory of a chat.
#[derive(Clone, Debug, PartialEq)]
pub enum Remember {
    /// Have this kind of memory.
    With(Kind),
    /// Write what is new into the summary.
    Update,
    /// Write it again from the first message.
    Anew,
    Stop,
    /// Have the version before count again.
    Undo,
    /// Have one of the earlier versions count again, by its place among them.
    BringBack(usize),
    /// Have it say this. A person wrote it.
    Write(String),
}

/// The memory somebody looks at, and what it was made from.
#[derive(Default)]
pub(super) struct Album {
    pub open: bool,
    seen: Option<Seen>,
}

#[derive(PartialEq)]
struct Seen {
    chat: String,
    rows: Rows,
    summary: Option<Summary>,
    kind: Kind,
    model: String,
    blocked: Option<String>,
}

/// Which memory a chat has. It says so itself, or it goes by the settings.
pub(super) fn kind(chat: &Chat, settings: &library::Settings) -> Kind {
    let word = |value: Option<&serde_json::Value>| value.and_then(|word| Kind::read(word.as_str()?));
    word(chat.metadata.get("memoryMode")).or_else(|| word(settings.get("memoryMode"))).unwrap_or_default()
}

fn style(settings: &library::Settings) -> Settings {
    settings.get("summary").map(Settings::read).unwrap_or_default()
}

fn summary(chat: &Chat) -> Option<Summary> {
    Summary::read(chat.metadata.get("summary"))
}

fn covered(chat: &Chat, summary: Option<&Summary>) -> Coverage {
    Coverage::of(&chat.messages, summary.map(|summary| &summary.now))
}

impl Service {
    pub(super) fn remember(&mut self, at: usize, what: Remember) {
        let open = &mut self.open[at];
        let resting = open.run.is_none();
        match what {
            Remember::With(kind) => {
                open.chat.metadata.insert("memoryMode".into(), kind.word().into());
                self.touched(at);
            }
            Remember::Update | Remember::Anew => {
                open.gave_up = false;
                self.begin_memory(at, what == Remember::Anew);
            }
            Remember::Stop => self.stop_memory(at),
            Remember::Undo if resting => self.keep_summary(at, summary(&self.open[at].chat).and_then(Summary::undo)),
            Remember::BringBack(version) if resting => {
                let back = summary(&self.open[at].chat).and_then(|summary| summary.bring_back(version));
                self.keep_summary(at, back);
            }
            Remember::Write(text) if resting => {
                let old = summary(&open.chat);
                let mut holds = covered(&open.chat, old.as_ref()).holds;
                if holds.is_empty() {
                    // Whoever writes one by hand has read the chat, so all of it is in there.
                    holds = covered(&open.chat, None).all().iter().map(|(_, print)| print.clone()).collect();
                }
                let mut new = old.unwrap_or_default();
                if js::trim(&text).is_empty() {
                    new.now.text.clear();
                } else {
                    (new.now.text, new.now.holds, new.now.until) = (text, Some(holds), None);
                }
                self.keep_summary(at, Some(new));
            }
            Remember::Undo | Remember::BringBack(_) | Remember::Write(_) => {}
        }
    }

    /// Has a chat's summary be this one.
    fn keep_summary(&mut self, at: usize, summary: Option<Summary>) {
        if let Some(summary) = summary {
            self.open[at].chat.metadata.insert("summary".into(), summary.write());
            self.touched(at);
        }
    }

    /// Writes a summary if enough is new, now that a reply has ended. Only in a chat that has grown
    /// since it was opened: nobody who opens an old one wants to pay for that. One that failed waits
    /// until somebody asks for it.
    pub(super) fn remember_by_itself(&mut self, at: usize) {
        let open = &mut self.open[at];
        let grown = open.chat.messages.len() > std::mem::replace(&mut open.seen, open.chat.messages.len());
        let (Some(stock), true) = (&self.stock, grown) else { return };
        let (settings, chat) = (&stock.shelf.settings, &open.chat);
        let style = style(settings);
        if !style.auto || kind(chat, settings) != Kind::Summary || open.gave_up {
            return;
        }
        if covered(chat, summary(chat).as_ref()).fresh().len() >= style.after && self.model_for(Job::Summary).is_ok() {
            self.begin_memory(at, false);
        }
    }

    /// Has a summary written: of what is new, or of everything once more.
    fn begin_memory(&mut self, at: usize, anew: bool) {
        if self.open[at].run.is_some() || self.open[at].reply.is_some() {
            return;
        }
        self.open[at].remembered = None;
        match self.gather(at, anew) {
            Ok(run) => {
                self.open[at].run = Some(run);
                self.go_on_remembering(at);
            }
            Err(why) => self.end_memory(at, Remembered::new(0, anew, Some(why))),
        }
    }

    /// Everything a summary is written from.
    fn gather(&mut self, at: usize, anew: bool) -> Result<Run, String> {
        let model = self.model_for(Job::Summary)?;
        let counter = self.counter(model.id());
        let Some(stock) = &self.stock else { return Err("There is no library open.".into()) };
        let (chat, settings) = (&self.open[at].chat, &stock.shelf.settings);
        let cast = Cast::read(chat, &stock.shelf);
        let scene = cast.scene(chat, settings);
        let Some(character) = &cast.character else {
            return Err(cast.lacks.unwrap_or("This character's card isn't in your library any more.").into());
        };
        let style = style(settings);
        let old = summary(chat);
        let coverage = covered(chat, old.as_ref());
        let new = if anew { coverage.all() } else { coverage.fresh() };
        if new.is_empty() {
            let why = if anew { "There is nothing to summarise yet." } else { "Nothing new to summarise." };
            return Err(why.into());
        }
        let (you, about_you) = match &cast.persona {
            Some(persona) if !persona.name.is_empty() => (&*persona.name, &*persona.description),
            Some(persona) => (SOMEBODY, &*persona.description),
            None => (SOMEBODY, ""),
        };
        let card = &character.card;
        let pair = Pair::new(character.name(), card.text("description"), card.text("scenario"), you, about_you);
        let told = memory::instructions(&style.prompt, style.words, &pair);
        if js::trim(&told).is_empty() {
            return Err("The summary prompt is empty.".into());
        }
        // A greeting is read as the chat shows it, with its macros filled in.
        let greeting = chat.messages.first().filter(|first| !first.yours);
        let greeting = greeting.map(|first| scene.fill(first.text(), "greeting"));
        let texts: Vec<(&Message, &str)> = new
            .iter()
            .map(|(at, _)| (&chat.messages[*at], greeting.as_deref().filter(|_| *at == 0)))
            .map(|(message, greeting)| (message, js::trim(greeting.unwrap_or(message.text()))))
            .collect();
        let lines = memory::lines(texts.into_iter(), &stock.shelf.scripts, &mut scene.macros(), &mut self.patterns);
        let mut kept = old.clone().unwrap_or_default();
        kept.put_away();
        Ok(Run {
            number: 0,
            anew,
            messages: new.iter().map(|(_, print)| print.clone()).collect(),
            done: 0,
            next: 0,
            lines,
            written: 0,
            cast: pair,
            told,
            summary: kept,
            text: old.filter(|_| !anew).map(|old| old.now.text).unwrap_or_default(),
            holds: if anew { Vec::new() } else { coverage.holds.clone() },
            keeps: style.hides.then_some(style.keeps),
            // What a chat leaves free for its reply, or more if a long summary is wanted.
            room: model.context().map(|holds| {
                let reserve = u64::from(style.words) * 2 + 512;
                prompt::room(holds).min(holds.saturating_sub(reserve) as usize)
            }),
            model,
            counter,
            preset: Preset::read(json!({ "temperature": style.temperature, "top_p": style.top_p })).unwrap_or_default(),
        })
    }

    /// Asks for the next part of a summary, or ends it when there is none.
    fn go_on_remembering(&mut self, at: usize) {
        while let Some(run) = &mut self.open[at].run {
            if run.is_done() {
                return self.finish_memory(at);
            }
            let asked = match run.go_on() {
                Ok(Some(messages)) => messages,
                Ok(None) => {
                    // The rest has nothing to say to a model, and that is known now.
                    let text = run.text.clone();
                    self.take_memory(at, &text);
                    continue;
                }
                Err(why) => return self.fail_memory(at, why),
            };
            let session = self.open[at].chat.id.clone();
            let Some(run) = &mut self.open[at].run else { return };
            let ask =
                Ask { preset: &run.preset, replies: 1, marks: &[], keep: Keep::default(), conversation: &session };
            let errand = Errand::new("summary", Arc::clone(&run.model), run.model.ask(&asked, &ask));
            run.number = errand.number;
            let character = self.open[at].chat.character.clone();
            if let Err(why) = self.send_out(errand, session, character, What::Memory) {
                return self.fail_memory(at, why);
            }
            break;
        }
        self.show();
        self.list();
    }

    /// Takes in a part of a summary. It is on the disk before the next one is paid for.
    fn take_memory(&mut self, at: usize, text: &str) {
        let open = &mut self.open[at];
        let Some(run) = &mut open.run else { return };
        run.take(text, js::date(now()));
        open.chat.metadata.insert("summary".into(), run.summary.write());
        self.touched(at);
        self.save();
    }

    /// Takes in what a model wrote for the errand with this number.
    pub(super) fn remembered(&mut self, number: u64, answer: Result<String, String>) {
        let asked = |open: &Open| open.run.as_ref().is_some_and(|run| run.number == number);
        let Some(at) = self.open.iter().position(asked) else { return };
        match answer.as_deref().map(js::trim) {
            Ok("") => self.fail_memory(at, "The summary model sent back nothing.".into()),
            Ok(text) => {
                self.take_memory(at, text);
                self.go_on_remembering(at);
            }
            Err(why) => self.fail_memory(at, why.clone()),
        }
    }

    /// Hides what a summary now stands in for, if that is wanted, and ends it.
    fn finish_memory(&mut self, at: usize) {
        let Some(run) = self.open[at].run.take() else { return };
        if let Some(keeps) = run.keeps {
            let chat = &mut self.open[at].chat;
            let old = to_hide(&chat.messages, &run.holds, keeps);
            let ids = chat.stand_in(&old, HIDER);
            self.changed(at, ids);
        }
        self.end_memory(at, Remembered::new(run.done, run.anew, None));
    }

    fn fail_memory(&mut self, at: usize, why: String) {
        let run = self.open[at].run.take();
        self.open[at].gave_up = true;
        let (done, anew) = run.map_or((0, false), |run| (run.done, run.anew));
        self.end_memory(at, Remembered::new(done, anew, Some(why)));
    }

    /// Stops one. What is written down by now stays.
    pub(super) fn stop_memory(&mut self, at: usize) {
        let Some(run) = self.open[at].run.take() else { return };
        self.call_off(|away| away.errand.number == run.number);
        self.end_memory(at, Remembered::new(run.done, run.anew, None));
    }

    fn end_memory(&mut self, at: usize, remembered: Remembered) {
        self.open[at].remembered = Some(Arc::new(remembered));
        self.show();
        self.list();
    }

    pub(super) fn look_at_memory(&mut self, open: bool) {
        self.album = Album { open, seen: None };
        if !open {
            self.shared.show(|view| view.memory = None);
        }
    }

    /// Shows the memory of the chat on screen, if somebody looks at it and it is another.
    pub(super) fn show_memory(&mut self) {
        if !self.album.open {
            return;
        }
        let current = self.current.as_ref().and_then(|id| self.open.iter().find(|open| open.chat.id == *id));
        let (Some(open), Some(stock)) = (current, &self.stock) else {
            if self.album.seen.take().is_some() {
                self.shared.show(|view| view.memory = None);
            }
            return;
        };
        let pick = stock.shelf.settings.pick(Job::Summary);
        let chosen = pick.or_else(|| stock.shelf.settings.pick(Job::Chat)).map(|pick| pick.model).unwrap_or_default();
        let seen = Seen {
            chat: open.chat.id.clone(),
            rows: Arc::clone(open.rows()),
            summary: summary(&open.chat),
            kind: kind(&open.chat, &stock.shelf.settings),
            blocked: super::chats::picked(&stock.shelf, Job::Summary, None).err(),
            model: chosen,
        };
        let same = |old: &Seen| Arc::ptr_eq(&old.rows, &seen.rows) && *old == seen;
        if self.album.seen.as_ref().is_some_and(same) {
            return;
        }
        let counter = self.counter(&seen.model);
        let mut covers = Covers::new(covered(&open.chat, seen.summary.as_ref()));
        covers.tokens = seen.summary.as_ref().map_or(0, |summary| counter.text(js::trim(&summary.now.text)));
        let hidden = open.chat.messages.iter().zip(&covers.ticks).filter(|(_, tick)| **tick == Tick::Hidden);
        covers.spares = hidden.map(|(message, _)| counter.text(message.text())).sum();
        let memory = Memory {
            chat: open.chat.id.as_str().into(),
            kind: seen.kind,
            versions: Recollection::all(seen.summary.as_ref()),
            covers,
            blocked: seen.blocked.as_deref().map(Into::into),
        };
        self.album.seen = Some(seen);
        self.shared.show(|view| view.memory = Some(Arc::new(memory)));
    }
}

/// What can be done about a recap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Retell {
    /// Have the chat with this id told again.
    Tell(String),
    /// That is enough of it. What there is can still be read.
    Stop,
    Close,
}

impl Service {
    pub(super) fn retell(&mut self, what: Retell) {
        match what {
            Retell::Tell(chat) => {
                self.call_off(|away| matches!(away.what, What::Recap));
                let begun = self.begin_recap(&chat);
                self.shared.show(|view| view.recap = begun.map(Arc::new));
            }
            Retell::Stop => {
                let so_far = self.away.iter().find(|away| matches!(away.what, What::Recap));
                let so_far = so_far.map(|away| away.errand.arriving.so_far().text);
                self.call_off(|away| matches!(away.what, What::Recap));
                if let Some(text) = so_far {
                    self.told(&text, Some(Ok(())));
                }
            }
            Retell::Close => {
                self.call_off(|away| matches!(away.what, What::Recap));
                self.shared.show(|view| view.recap = None);
            }
        }
    }

    fn begin_recap(&mut self, chat: &str) -> Option<Recap> {
        let at = self.position(chat)?;
        let model = self.model_for(Job::Chat);
        let name = self.desk().model.as_ref().map(|picked| Arc::clone(&picked.name));
        let chat = &self.open[at].chat;
        let mut recap = Recap {
            number: 0,
            chat: chat.id.as_str().into(),
            title: chat.title.as_str().into(),
            model: name,
            text: Arc::default(),
            dropped: 0,
            ended: None,
        };
        let begun = model.and_then(|model| {
            let (errand, dropped) = self.recap_errand(at, model)?;
            let (number, chat) = (errand.number, &self.open[at].chat);
            let (session, character) = (chat.id.clone(), chat.character.clone());
            self.send_out(errand, session, character, What::Recap)?;
            Ok((number, dropped))
        });
        match begun {
            Ok((number, dropped)) => (recap.number, recap.dropped) = (number, dropped),
            Err(why) => recap.ended = Some(Err(why.into())),
        }
        Some(recap)
    }

    /// Nothing of the preset goes into it: a recap is a reading of the chat, and not a part of it.
    fn recap_errand(&self, at: usize, model: Arc<Model>) -> Result<(Errand, usize), String> {
        let chat = &self.open[at].chat;
        let counter = self.counter(model.id());
        let room = model.context().map(prompt::room);
        let asked = recap::ask(&chat.messages, room, |messages| counter.request(messages));
        let asked = asked.ok_or("The recap does not fit into what the chat model can read.")?;
        if asked.told == 0 {
            return Err("This chat has nothing to recap yet.".into());
        }
        let preset = Preset::default();
        let ask = Ask { preset: &preset, replies: 1, marks: &[], keep: Keep::default(), conversation: &chat.id };
        let outgoing = model.ask(&asked.messages, &ask);
        Ok((Errand::new("recap", model, outgoing), asked.dropped))
    }

    /// Shows more of the recap, unless replies are only to be read once they are finished.
    pub(super) fn tell_more(&mut self, number: u64) {
        let out = |away: &&Away| away.errand.number == number && matches!(away.what, What::Recap);
        let Some(away) = self.away.iter().find(out) else { return };
        if self.reveals() {
            let text = away.errand.arriving.so_far().text;
            self.told(&text, None);
        }
    }

    pub(super) fn told(&self, text: &str, ended: Option<Result<(), Arc<str>>>) {
        self.shared.show(|view| {
            if let Some(recap) = &mut view.recap {
                *recap = Arc::new(Recap { text: js::trim(text).into(), ended, ..(**recap).clone() });
            }
        });
    }
}
