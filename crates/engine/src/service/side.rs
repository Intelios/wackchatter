//! The side chats: one for each session, asked and answered without the session noticing.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use jiff::Timestamp;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use wackchatter_library::{Job, SessionFolder, Thinks};
use wackchatter_story::js;

use super::sessions::{Now, Run, lock};
use super::{Service, Step};
use crate::cocreator::side::{self, Said};
use crate::cocreator::{Event, Writer};
use crate::reply::{BEAT, next};
use crate::session::Drafting;
use crate::session::side::{Aside, Beside, Kept, Spoken};

/// The side chat of one session.
#[derive(Default)]
pub(super) struct Side {
    kept: Option<Kept>,
    run: Option<Run>,
    /// Who is answering.
    by: Option<Arc<str>>,
    trouble: Option<Arc<str>>,
}

impl Side {
    /// Reads the one beside a session that was just opened. One that is torn is none.
    pub fn of(folder: &SessionFolder) -> Self {
        let kept = std::fs::read_to_string(folder.side()).ok();
        Self { kept: kept.and_then(|text| serde_json::from_str(&text).ok()), ..Self::default() }
    }

    pub fn is_busy(&self) -> bool {
        self.run.is_some()
    }
}

impl Service {
    fn keep_side(&mut self, at: usize) {
        let sitting = &self.sittings[at];
        let text = sitting.side.kept.as_ref().and_then(|kept| serde_json::to_string(kept).ok()).unwrap_or_default();
        if let Err(why) = sitting.folder.write(&sitting.folder.side(), &text) {
            self.refuse(&why.to_string());
        }
    }

    pub(super) fn aside(&mut self, at: usize, what: Aside) {
        self.sittings[at].side.trouble = None;
        match what {
            Aside::Say(text) => {
                let text = js::trim(&text);
                if text.is_empty() || self.sittings[at].side.is_busy() {
                    return;
                }
                let said = Spoken { yours: true, text: text.into(), model: None, cut: false };
                if let Some(kept) = &mut self.sittings[at].side.kept {
                    kept.said.push(said);
                } else {
                    let Some(stock) = &self.stock else { return };
                    let desk = self.sittings[at].desk();
                    let background = side::background(&desk, &stock.references(&desk));
                    let from = desk.entries().len();
                    drop(desk);
                    let kept = Kept { taken: Timestamp::now(), from, background, said: vec![said] };
                    self.sittings[at].side.kept = Some(kept);
                }
                self.answer_aside(at);
            }
            Aside::Again => {
                if self.sittings[at].side.is_busy() {
                    return;
                }
                let Some(kept) = &mut self.sittings[at].side.kept else { return };
                if kept.said.last().is_some_and(|last| !last.yours) {
                    kept.said.pop();
                }
                self.answer_aside(at);
            }
            Aside::Stop => {
                if let Some(run) = &self.sittings[at].side.run {
                    run.stop.cancel();
                }
            }
            Aside::Fresh => {
                self.stop_side(at);
                self.sittings[at].side = Side::default();
                self.keep_side(at);
            }
        }
    }

    /// Has the last question answered, and writes down that it was asked.
    fn answer_aside(&mut self, at: usize) {
        self.keep_side(at);
        if let Err(why) = self.run_side(at) {
            self.sittings[at].side.trouble = Some(why.into());
        }
    }

    fn run_side(&mut self, at: usize) -> Result<(), String> {
        let model = self.model_at(Job::SideChat, None, Some(Thinks::Side))?;
        let name = self.side_model().map(|model| model.name);
        let counter = self.counter(model.id());
        let (kind, sampling) = {
            let desk = self.sittings[at].desk();
            (desk.kind(), self.stock.as_ref().and_then(|stock| stock.samplers(&desk)))
        };
        let sitting = &mut self.sittings[at];
        let Some(kept) = &sitting.side.kept else { return Ok(()) };
        let effort = sampling.as_ref().map_or_else(Default::default, |preset| preset.effort());
        let writer = Writer { model: &model, provider: model.provider(), effort, sampling: sampling.as_deref() };
        let said: Vec<(bool, &str)> = kept.said.iter().map(|one| (one.yours, &*one.text)).collect();
        let outgoing = Arc::new(side::asking(&writer, &sitting.id, kind, &kept.background, &said));
        let runtime = self.runtime.as_ref().map_err(ToString::to_string)?;
        let (number, stop, doing) = (next(), CancellationToken::new(), Arc::new(Mutex::new(Now::default())));
        sitting.side.by = name;
        sitting.side.run = Some(Run { number, began: Instant::now(), stop: stop.clone(), now: Arc::clone(&doing) });
        let steps = self.steps.clone();
        runtime.spawn(async move {
            let news = Notify::new();
            let tell = |event: Event| {
                if lock(&doing).hear(event, 0, (&model, "cocreatorSideChat", &counter)) {
                    news.notify_one();
                }
            };
            let writer = Writer { model: &model, provider: model.provider(), effort, sampling: sampling.as_deref() };
            let beat = async {
                loop {
                    news.notified().await;
                    // The queue is only gone when the app is.
                    let _ = steps.send(Step::More(number));
                    tokio::time::sleep(BEAT).await;
                }
            };
            let said = tokio::select! {
                biased;
                said = side::answer(outgoing, &writer, &stop, &tell) => said,
                never = beat => never,
            };
            let _ = steps.send(Step::Aside(number, said));
        });
        Ok(())
    }

    fn side_running(&self, number: u64) -> Option<usize> {
        self.sittings.iter().position(|sitting| sitting.side.run.as_ref().is_some_and(|run| run.number == number))
    }

    /// Shows what more there is of an answer. `false` when it isn't one of a side chat.
    pub(super) fn more_of_a_side(&mut self, number: u64) -> bool {
        let Some(at) = self.side_running(number) else { return false };
        self.count_side(at);
        if self.at_sitting(at) {
            self.show_session();
        }
        true
    }

    pub(super) fn aside_ended(&mut self, number: u64, said: Said) {
        let Some(at) = self.side_running(number) else { return };
        self.settle_side(at, said);
        self.show_session();
    }

    fn count_side(&self, at: usize) {
        let Some(run) = &self.sittings[at].side.run else { return };
        let used = std::mem::take(&mut lock(&run.now).used);
        self.write_down(at, &used);
    }

    /// Stops an answer at once, and keeps what there is of it.
    pub(super) fn stop_side(&mut self, at: usize) {
        let Some(run) = &self.sittings[at].side.run else { return };
        run.stop.cancel();
        let text = lock(&run.now).arrived.text.clone();
        self.settle_side(at, Said { text, cut: true, why: None });
    }

    fn settle_side(&mut self, at: usize, said: Said) {
        self.count_side(at);
        let side = &mut self.sittings[at].side;
        side.run = None;
        side.trouble = said.why.map(Into::into);
        let text = js::trim(&said.text);
        if let Some(kept) = side.kept.as_mut().filter(|_| !text.is_empty()) {
            kept.said.push(Spoken { yours: false, text: text.into(), model: side.by.take(), cut: said.cut });
            self.keep_side(at);
        }
    }

    fn side_model(&mut self) -> Option<super::Picked> {
        let stock = self.stock.as_mut()?;
        let pick = stock.shelf.settings.pick(Job::SideChat)?;
        Some(stock.picked(pick, Thinks::Side, &self.almanac))
    }

    pub(super) fn show_side(&mut self, at: usize) -> Arc<Beside> {
        let model = self.side_model();
        let shown = self.stock.as_ref().is_none_or(|stock| stock.shows_creating());
        let sitting = &self.sittings[at];
        let side = &sitting.side;
        let live = side.run.as_ref().map(|run| {
            let now = lock(&run.now);
            let text = |text: &str| if shown { js::trim(text) } else { "" }.into();
            Arc::new(Drafting {
                began: run.began,
                thoughts: text(&now.arrived.thoughts),
                text: text(&now.arrived.text),
                writing: None,
                written: Vec::new(),
                again: now.arrived.again.clone(),
                folding: false,
            })
        });
        Arc::new(Beside {
            taken: side.kept.as_ref().map(|kept| kept.taken),
            behind: side.kept.as_ref().is_some_and(|kept| sitting.went_on(kept.from)),
            said: side.kept.as_ref().map(|kept| kept.said.clone().into()).unwrap_or_default(),
            live,
            trouble: side.trouble.clone(),
            model,
        })
    }
}
