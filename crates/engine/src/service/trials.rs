//! What becomes of the chats a preset is tried in.
//!
//! They are chats like any other, only that they lie beside their session, go by the draft in place of
//! the preset in use, and change nothing that other chats share.

use std::sync::Arc;
use std::time::Instant;

use serde_json::{Map, Value, json};
use wackchatter_library::{Job, SessionFolder, Thinks};
use wackchatter_story::card::Card;
use wackchatter_story::chat::{Chat, Message, Sender};
use wackchatter_story::draft::Side;
use wackchatter_story::js;
use wackchatter_story::macros::{Variables, read_variables, write_variables};
use wackchatter_story::prompt::Kind;
use wackchatter_story::random::Random;
use wackchatter_story::regex::Script;

use super::chats::{Stocked, picked};
use super::sessions::Sitting;
use super::{Service, Step, now};
use crate::cast::{self, Cast, NO_CARD, Wanted};
use crate::cocreator::{Desk, Entry, Given, Kind as About};
use crate::ledger::Whose;
use crate::open::Open;
use crate::reply::{Asked, End, listen};
use crate::session::trials::{self, GIVEN, Line, RAN, Ran, Setup, Trials, Try, With};

/// The bench of one session.
#[derive(Default)]
pub(super) struct Bench {
    list: Vec<Trial>,
    /// The one on screen.
    at: usize,
    /// The tests a model asked for that somebody has run or turned down, by their line.
    dealt: Vec<usize>,
    /// Whoever somebody would most likely try it with.
    usual: Arc<Setup>,
}

struct Trial {
    setup: Arc<Setup>,
    open: Open,
    /// The variables all chats would share.
    global: Variables,
    /// What the reply that is being written goes by: which side, and which version of it.
    running: Option<(Side, u32)>,
}

impl Bench {
    /// Whether a reply is being written in any of them.
    pub fn is_busy(&self) -> bool {
        self.list.iter().any(|trial| trial.open.reply.is_some())
    }

    fn current(&mut self) -> Option<&mut Trial> {
        self.list.get_mut(self.at)
    }

    /// Somebody a preset is tried with is called something else now.
    pub fn follow_card(&mut self, from: &str, to: Option<&str>) {
        let Some(to) = to else { return };
        for trial in &mut self.list {
            if trial.setup.card.as_deref() == Some(from) {
                Arc::make_mut(&mut trial.setup).card = Some(to.to_owned());
                to.clone_into(&mut trial.open.chat.character);
            }
        }
    }

    fn writing(&self, number: u64) -> Option<usize> {
        self.list.iter().position(|trial| trial.open.reply.as_ref().is_some_and(|reply| reply.number == number))
    }

    fn store(&self) -> String {
        let tests = self.list.iter().map(|trial| {
            json!({
                "setup": *trial.setup,
                "global": write_variables(&trial.global),
                "chat": js::parse(&trial.open.chat.to_json()).unwrap_or_default(),
            })
        });
        js::stringify(&json!({ "at": self.at, "dealt": self.dealt, "tests": tests.collect::<Vec<_>>() }))
    }
}

impl Trial {
    fn cast(&self) -> cast::Trial {
        let Setup { books, scripts, .. } = &*self.setup;
        cast::Trial { books: books.clone(), scripts: *scripts, global: self.global.clone() }
    }

    /// The last reply, and what each take of it was written with.
    fn runs(&self, now: u32, before: u32) -> Option<(&Message, Vec<Ran>)> {
        let reply = trials::last_reply(&self.open.chat)?;
        Some((reply, trials::runs(reply, now, before)))
    }

    fn scripts<'a>(&self, stock: &'a Stocked) -> &'a [Script] {
        if self.setup.scripts { &stock.shelf.scripts } else { &[] }
    }
}

/// The tests a model asked for in this conversation, by their line.
fn wishes(desk: &Desk) -> impl Iterator<Item = (usize, &crate::cocreator::Test)> {
    desk.thread().filter_map(|(line, entry)| match entry {
        Entry::Answer { test: Some(test), .. } => Some((line, test)),
        _ => None,
    })
}

impl Service {
    /// Reads the bench of a session that was just opened.
    pub(super) fn set_up_bench(&mut self, folder: &SessionFolder) -> Bench {
        let usual = Arc::new(self.usual_setup());
        let Some(stock) = &self.stock else { return Bench::default() };
        let kept = std::fs::read_to_string(folder.tests()).ok().and_then(|text| js::parse(&text).ok());
        let kept = kept.unwrap_or_default();
        let mut bench = Bench {
            usual,
            at: kept.get("at").and_then(Value::as_u64).unwrap_or_default() as usize,
            dealt: kept.get("dealt").and_then(|dealt| serde_json::from_value(dealt.clone()).ok()).unwrap_or_default(),
            list: Vec::new(),
        };
        for test in kept.get("tests").and_then(Value::as_array).into_iter().flatten() {
            let part = |key: &str| test.get(key).cloned().unwrap_or_default();
            let Ok(chat) = Chat::from_json(&js::stringify(&part("chat"))) else { continue };
            let setup: Setup = serde_json::from_value(part("setup")).unwrap_or_default();
            let open = Open::new(chat, &stock.shelf, &self.portraits, &mut self.patterns);
            let trial = Trial { setup: setup.into(), open, global: read_variables(&part("global")), running: None };
            bench.list.push(trial);
        }
        bench.at = bench.at.min(bench.list.len().saturating_sub(1));
        bench
    }

    fn keep_bench(&mut self, at: usize) {
        let sitting = &mut self.sittings[at];
        // It goes on without the file, and the next change tries again.
        if let Err(why) = sitting.folder.write(&sitting.folder.tests(), &sitting.bench.store()) {
            self.refuse(&why.to_string());
        }
    }

    /// Does something on the bench. What there is to say about it is said there.
    pub(super) fn try_out(&mut self, at: usize, what: Try) -> Result<(), String> {
        match what {
            Try::Begin(setup) => self.begin_trial(at, setup)?,
            Try::Show(n) => {
                let bench = &mut self.sittings[at].bench;
                bench.at = n.min(bench.list.len().saturating_sub(1));
            }
            Try::Over => {
                let setup = self.sittings[at].bench.current().map(|trial| Setup::clone(&trial.setup));
                if let Some(setup) = setup {
                    self.begin_trial(at, setup)?;
                }
            }
            Try::Remove(n) => {
                if n < self.sittings[at].bench.list.len() {
                    self.settle_trial(at, n, End::Stopped);
                    let bench = &mut self.sittings[at].bench;
                    bench.list.remove(n);
                    bench.at = if n < bench.at { bench.at - 1 } else { bench.at };
                    bench.at = bench.at.min(bench.list.len().saturating_sub(1));
                }
            }
            Try::Say(text) => self.say_on_bench(at, &text),
            Try::Run(side) => self.run_trial(at, Kind::Swipe, side),
            Try::Take(n) => {
                if let Some(trial) = self.sittings[at].bench.current().filter(|trial| trial.open.reply.is_none())
                    && let Some(last) = trial.open.chat.messages.last().map(|last| last.id.clone())
                {
                    trial.open.chat.select(&last, n);
                    if trial.open.chat.messages.len() == 1 {
                        // Another greeting, which it begins with from here on.
                        trial.setup = Arc::new(Setup { greeting: n, ..Setup::clone(&trial.setup) });
                    }
                    self.draw_trial(at);
                }
            }
            Try::Stop => {
                let n = self.sittings[at].bench.at;
                self.settle_trial(at, n, End::Stopped);
            }
            Try::Asked { line, run } => {
                let test = {
                    let desk = self.sittings[at].desk();
                    wishes(&desk).find(|(other, _)| *other == line).map(|(_, test)| test.clone())
                };
                let Some(test) = test else { return Ok(()) };
                if run {
                    let setup = self.sittings[at].bench.current().map(|trial| Setup::clone(&trial.setup));
                    let begun = self.sittings[at].bench.current().is_some_and(|trial| {
                        trial.open.reply.is_some() || trial.open.chat.messages.iter().any(|message| message.yours)
                    });
                    match setup {
                        None => {
                            let setup = Setup::clone(&self.sittings[at].bench.usual);
                            self.begin_trial(at, setup)?;
                        }
                        Some(setup) if test.restart && begun => self.begin_trial(at, setup)?,
                        Some(_) => {}
                    }
                    self.say_on_bench(at, &test.message);
                }
                self.sittings[at].bench.dealt.push(line);
            }
            // The Co-Creator hears of it where everything else is said to it.
            Try::Give { .. } => {}
        }
        self.keep_bench(at);
        Ok(())
    }

    /// Whoever was talked to last, played as who you are now.
    fn usual_setup(&self) -> Setup {
        let Some(stock) = &self.stock else { return Setup::default() };
        let last = stock.chats.list().ok().and_then(|chats| {
            let there = |card: &str| stock.people.iter().any(|person| *person.card == *card);
            chats.into_iter().map(|chat| chat.character).find(|card| there(card))
        });
        let settings = &stock.shelf.settings;
        Setup {
            card: last.or_else(|| stock.people.first().map(|person| person.card.to_string())),
            persona: settings.persona().filter(|id| stock.persona(id).is_some()).map(str::to_owned),
            greeting: 0,
            books: settings.lorebooks().map(str::to_owned).collect(),
            scripts: true,
        }
    }

    fn begin_trial(&mut self, at: usize, setup: Setup) -> Result<(), String> {
        let Some(stock) = &self.stock else { return Err("There is no library open.".into()) };
        let (file, card) = match &setup.card {
            None => (NO_CARD, Card::blank()),
            Some(file) => match stock.shelf.library.character(file).map_err(|error| error.to_string())? {
                Some(character) => (&**file, character.card),
                None => return Err("This character's card isn't in your library any more.".into()),
            },
        };
        let now = now();
        let mut chat = Chat::start(file, &card, setup.persona.as_deref(), "off", (now, &js::date(now)));
        if let Some(first) = chat.messages.first().map(|first| first.id.clone()) {
            chat.select(&first, setup.greeting);
        }
        let global = stock.shelf.settings.variables();
        let open = Open::new(chat, &stock.shelf, &self.portraits, &mut self.patterns);
        let bench = &mut self.sittings[at].bench;
        bench.list.push(Trial { setup: setup.into(), open, global, running: None });
        bench.at = bench.list.len() - 1;
        self.draw_trial(at);
        Ok(())
    }

    /// Draws the one on screen again.
    fn draw_trial(&mut self, at: usize) {
        let Some(stock) = &self.stock else { return };
        if let Some(trial) = self.sittings[at].bench.current() {
            let scripts = trial.scripts(stock);
            trial.open.draw(scripts, &mut self.patterns);
        }
    }

    /// The preset on one side, and a number for what it says.
    fn side(&self, at: usize, side: Side) -> Option<(Arc<wackchatter_story::preset::Preset>, u32)> {
        let stock = self.stock.as_ref()?;
        let desk = self.sittings[at].desk();
        let draft = if side == Side::Here { desk.draft() } else { desk.base() };
        // The file has what no draft knows of, and is asked for that alone.
        let file = desk.file().and_then(|file| stock.shelf.library.preset(file).ok()?).unwrap_or_default();
        Some((Arc::new(draft.onto_preset(&file)), trials::version(draft)))
    }

    fn say_on_bench(&mut self, at: usize, text: &str) {
        if js::trim(text).is_empty() {
            return;
        }
        let Some((preset, _)) = self.side(at, Side::Here) else { return };
        let Some(stock) = &self.stock else { return };
        let Some(trial) = self.sittings[at].bench.current().filter(|trial| trial.open.reply.is_none()) else { return };
        let cast = Cast::trying(&trial.open.chat, &stock.shelf, preset, trial.cast());
        let sent = cast.scene(&trial.open.chat, &stock.shelf.settings).send(text);
        if let Some(local) = &sent.local {
            trial.open.chat.set_variables(local);
        }
        if let Some(global) = sent.global {
            trial.global = global;
        }
        if js::trim(&sent.text).is_empty() {
            return;
        }
        let persona = trial.setup.persona.as_ref().and_then(|id| stock.persona(id));
        let sender = persona.map_or(Sender::NoPersona, |persona| Sender::Persona(persona.id.clone()));
        let name = trials::called(persona.map(|persona| &*persona.name)).to_owned();
        trial.open.chat.say(Random::new().uuid(), &name, sender, js::trim(&sent.text), &js::date(now()));
        self.draw_trial(at);
        self.run_trial(at, Kind::Send, Side::Here);
    }

    /// Has the last thing answered, with the preset on this side.
    fn run_trial(&mut self, at: usize, kind: Kind, side: Side) {
        let Some(trial) = self.sittings[at].bench.current() else { return };
        // Nobody has another greeting written.
        if trial.open.reply.is_some() || !trial.open.chat.messages.iter().any(|message| message.yours) {
            return;
        }
        if trial.open.begin(kind, now())
            && let Err(why) = self.ask_trial(at, kind, side)
        {
            let n = self.sittings[at].bench.at;
            self.settle_trial(at, n, End::Failed(why));
        }
    }

    fn ask_trial(&mut self, at: usize, kind: Kind, side: Side) -> Result<(), String> {
        let model = self.model_at(Job::Bench, None, Some(Thinks::Chat))?;
        let counter = self.counter(model.id());
        let (preset, version) = self.side(at, side).ok_or("There is no library open.")?;
        let shown = self.reveals();
        let Some(stock) = &self.stock else { return Ok(()) };
        let Some(trial) = self.sittings[at].bench.current() else { return Ok(()) };
        let cast = Cast::trying(&trial.open.chat, &stock.shelf, Arc::clone(&preset), trial.cast());
        let wanted = Wanted { kind, ..Wanted::default() };
        let ready = cast.ask(&trial.open.chat, &wanted, &stock.shelf, &model, &counter);
        let ready = Arc::new(ready.ok_or_else(|| cast.lacks.unwrap_or("There is nothing to reply to."))?);
        if let Some(local) = &ready.prompt.local {
            trial.open.chat.set_variables(local);
        }
        if let Some(global) = &ready.prompt.global {
            trial.global.clone_from(global);
        }
        let runtime = self.runtime.as_ref().map_err(ToString::to_string)?;
        trial.running = Some((side, version));
        let Some(writing) = &mut trial.open.reply else { return Ok(()) };
        writing.whole = !(shown && preset.streams());
        let asked = Asked { model: Arc::clone(&model), preset: None, ready: Arc::clone(&ready), sent: Instant::now() };
        self.inspector.begin(&trial.open.chat.id, writing, &asked, &counter);
        writing.asked = Some(asked);
        let (number, arriving, stop, steps) =
            (writing.number, Arc::clone(&writing.arriving), writing.stop.clone(), self.steps.clone());
        runtime.spawn(async move {
            // The queue is only gone when the app is.
            let tell = || _ = steps.send(Step::More(number));
            let end = listen(&model, &ready.outgoing, &arriving, &stop, tell).await;
            let _ = steps.send(Step::Ended(number, end));
        });
        trial.open.hear();
        Ok(())
    }

    /// Which of the trials this reply is written in.
    fn trial_writing(&self, number: u64) -> Option<(usize, usize)> {
        self.sittings.iter().enumerate().find_map(|(at, sitting)| Some((at, sitting.bench.writing(number)?)))
    }

    /// Shows what more there is of a reply on a bench. `false` when it isn't one.
    pub(super) fn more_of_a_trial(&mut self, number: u64) -> bool {
        let Some((at, n)) = self.trial_writing(number) else { return false };
        self.sittings[at].bench.list[n].open.hear();
        if self.at_sitting(at) {
            self.show_session();
        }
        true
    }

    /// The same when there is no more of it. What isn't one is given back.
    pub(super) fn trial_ended(&mut self, number: u64, end: End) -> Option<End> {
        let Some((at, n)) = self.trial_writing(number) else { return Some(end) };
        self.settle_trial(at, n, end);
        self.keep_bench(at);
        self.show_session();
        None
    }

    fn settle_trial(&mut self, at: usize, n: usize, end: End) {
        let Some(trial) = self.sittings[at].bench.list.get_mut(n) else { return };
        let Some(writing) = trial.open.reply.take() else { return };
        let running = trial.running.take();
        writing.stop.cancel();
        let counter = self.counter(writing.asked.as_ref().map_or("", |asked| asked.model.id()));
        let mut settled = writing.settle(end, now(), &counter);
        let sitting = &mut self.sittings[at];
        let trial = &mut sitting.bench.list[n];
        if let (Some(used), Some(stock)) = (&mut settled.used, &self.stock)
            && stock.logs()
        {
            used.feature = "presetTest";
            let character = trial.setup.card.as_deref().unwrap_or_default();
            self.ledger.add(Whose { library_id: &stock.identity, session_id: &sitting.id, character }, used);
        }
        if let Some((_, version)) = running {
            let note = |extra: &mut Map<String, Value>| _ = extra.insert(RAN.into(), version.into());
            note(&mut settled.reply.extra);
            settled.reply.others.iter_mut().for_each(|(_, extra)| note(extra));
        }
        trial.open.trouble = settled.trouble.map(Into::into);
        self.inspector.end(&writing.id, settled.reply.extra.get("trace"), trial.open.trouble.as_ref());
        if let Some(place) = &writing.place {
            trial.open.chat.put(place, settled.reply);
        }
        trial.open.hear();
        if let Some(stock) = &self.stock {
            let scripts = trial.scripts(stock);
            trial.open.draw(scripts, &mut self.patterns);
        }
    }

    /// Ends whatever is being written on a session's bench.
    pub(super) fn stop_trials(&mut self, at: usize) {
        if self.sittings[at].bench.is_busy() {
            (0..self.sittings[at].bench.list.len()).for_each(|n| self.settle_trial(at, n, End::Stopped));
            self.keep_bench(at);
        }
    }

    /// The last reply on the bench, for the Co-Creator to look at.
    pub(super) fn hand_over(&mut self, at: usize, with: With) -> Option<Given> {
        let (now, before) = self.sittings[at].versions();
        let stock = self.stock.as_ref()?;
        let bench = &mut self.sittings[at].bench;
        let trial = bench.list.get_mut(bench.at)?;
        let reply = trials::last_reply(&trial.open.chat)?;
        let ready = reply.current().extra("generation_id").and_then(Value::as_str);
        let ready = ready.and_then(|id| self.inspector.request(id));
        let persona = trial.setup.persona.as_ref().and_then(|id| stock.persona(id));
        let persona = persona.map(|persona| &*persona.name);
        let runs = trials::runs(reply, now, before);
        let given = trials::report(&trial.open.chat, (persona, &runs), with, ready.as_deref())?;
        if let Some(last) = trial.open.chat.messages.last_mut() {
            last.current_mut().set_extra(GIVEN, true);
        }
        self.keep_bench(at);
        Some(given)
    }

    /// The bench as the window draws it. A card has none.
    pub(super) fn show_bench_of(&mut self, at: usize) -> Option<Arc<Trials>> {
        let stock = self.stock.as_mut()?;
        let sitting = &self.sittings[at];
        if sitting.kind() != About::Preset {
            return None;
        }
        let (now, before) = sitting.versions();
        let bench = &sitting.bench;
        let lines = bench.list.iter().map(|trial| {
            let card = trial.setup.card.as_deref();
            let person = card.and_then(|card| stock.people.iter().find(|person| *person.card == *card));
            let face = person.map(|person| Arc::new(super::sessions::face_of(person)));
            Line {
                id: trial.open.chat.id.as_str().into(),
                who: trial.open.transcript().character,
                face,
                writing: trial.open.reply.is_some(),
                behind: trial.runs(now, before).is_some_and(|(reply, runs)| !runs[reply.selected()].current),
            }
        });
        let list = lines.collect();
        let trial = bench.list.get(bench.at);
        let last = trial.and_then(|trial| trial.runs(now, before));
        let take = last.as_ref().map(|(reply, _)| reply.current());
        let id = take.and_then(|take| take.extra("generation_id")).and_then(Value::as_str);
        let asked = {
            let desk = sitting.desk();
            let mut open: Vec<_> = wishes(&desk).filter(|(line, _)| !bench.dealt.contains(line)).collect();
            open.pop().map(|(line, test)| trials::Asked { line, test: Arc::new(test.clone()), more: open.len() })
        };
        let trials = Trials {
            list,
            at: bench.at,
            setup: trial.map(|trial| Arc::clone(&trial.setup)),
            chat: trial.map(|trial| Arc::new(trial.open.transcript())),
            showing: last.as_ref().map_or(0, |(reply, _)| reply.selected()),
            running: trial.and_then(|trial| trial.running).map(|(side, _)| side),
            changed: now != before,
            kept: id.is_some_and(|id| self.inspector.request(id).is_some()),
            given: take.is_some_and(|take| take.extra(GIVEN).is_some()),
            ran: last.map(|(_, runs)| runs).unwrap_or_default().into(),
            asked,
            usual: Arc::clone(&bench.usual),
            model: None,
            blocked: picked(&stock.shelf, Job::Bench, None).err().map(Into::into),
        };
        let pick = stock.shelf.settings.pick(Job::Bench).or_else(|| stock.shelf.settings.pick(Job::Chat));
        let model = pick.map(|pick| stock.picked(pick, Thinks::Chat, &self.almanac));
        Some(Arc::new(Trials { model, ..trials }))
    }
}

impl Sitting {
    /// Numbers for the draft as it stands and for what it was before.
    fn versions(&self) -> (u32, u32) {
        let desk = self.desk();
        (trials::version(&desk.typed_draft()), trials::version(desk.base()))
    }
}
