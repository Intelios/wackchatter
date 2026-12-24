//! What a model is asked for that is no reply in a chat.
//!
//! An answer comes in through the same queue as everything else, and is only used if somebody still
//! wants it by then.

use std::sync::Arc;

use wackchatter_library::{self as library, Job};
use wackchatter_story::chat::Chat;
use wackchatter_story::preset::Preset;
use wackchatter_story::random::Random;
use wackchatter_story::sketch::{self, Sketch, Source};
use wackcore::Keep;

use super::{Service, Step, now};
use crate::cast::Cast;
use crate::ledger::Whose;
use crate::model::Ask;
use crate::reply::{End, Errand, listen};

/// Somebody out on an errand.
pub(super) struct Away {
    pub errand: Errand,
    /// What a few of them have in common, for the usage log and for whoever has it in the cache.
    session: String,
    /// The card it is about, if the log is to know.
    character: String,
    pub what: What,
}

/// What an answer is for.
pub(super) enum What {
    Sketch,
    /// Part of a chat's summary.
    Memory,
    Recap,
}

/// A persona being made out of a character's card.
#[derive(Clone, Debug, PartialEq)]
pub struct Sketching {
    /// Another one each time a model is asked.
    pub number: u64,
    /// The card's file.
    pub card: Arc<str>,
    /// What came of it, once something has. An error is a sentence for whoever is waiting.
    pub came: Option<Result<Arc<Sketch>, Arc<str>>>,
}

impl Service {
    /// Asks a model for something. Says which number the answer will have.
    pub(super) fn send_out(
        &mut self,
        errand: Errand,
        session: String,
        character: String,
        what: What,
    ) -> Result<u64, String> {
        let runtime = self.runtime.as_ref().map_err(ToString::to_string)?;
        let (number, model, outgoing) = (errand.number, Arc::clone(&errand.model), Arc::clone(&errand.outgoing));
        let (arriving, stop, steps) = (Arc::clone(&errand.arriving), errand.stop.clone(), self.steps.clone());
        runtime.spawn(async move {
            // The queue is only gone when the app is.
            let tell = || _ = steps.send(Step::More(number));
            let end = listen(&model, &outgoing, &arriving, &stop, tell).await;
            let _ = steps.send(Step::Ended(number, end));
        });
        self.away.push(Away { errand, session, character, what });
        Ok(number)
    }

    /// Ends the errands nobody wants to hear of any more. What they have used until now has been
    /// used.
    pub(super) fn call_off(&mut self, unwanted: impl Fn(&Away) -> bool) {
        while let Some(at) = self.away.iter().position(&unwanted) {
            let away = self.away.swap_remove(at);
            away.errand.stop.cancel();
            let _ = self.note_down(&away, End::Stopped);
        }
    }

    pub(super) fn call_everybody_off(&mut self) {
        self.call_off(|_| true);
    }

    /// Writes down what an errand used, and says what came of it.
    fn note_down(&self, away: &Away, end: End) -> Result<String, String> {
        let counter = self.counter(away.errand.model.id());
        let (answer, used) = away.errand.settle(end, now(), &counter);
        if let (Some(used), Some(stock)) = (&used, &self.stock)
            && stock.logs()
        {
            let whose = Whose { library_id: &stock.identity, session_id: &away.session, character: &away.character };
            self.ledger.add(whose, used);
        }
        answer
    }

    /// Takes in what the errand with this number brought.
    pub(super) fn came_back(&mut self, number: u64, end: End) {
        // It may have been called off, and forgotten, before its last word got here.
        let Some(at) = self.away.iter().position(|away| away.errand.number == number) else { return };
        let away = self.away.swap_remove(at);
        let answer = self.note_down(&away, end);
        match away.what {
            What::Memory => self.remembered(number, answer),
            What::Recap => {
                // What came before it broke off is still worth reading.
                let text = away.errand.arriving.so_far().text;
                match answer {
                    Ok(text) => self.told(&text, Some(Ok(()))),
                    Err(why) => self.told(&text, Some(Err(why.into()))),
                }
            }
            What::Sketch => {
                let called = self.sketched.as_ref().map(|sketched| sketched.called.clone()).unwrap_or_default();
                let sketch = answer.and_then(|answer| sketch::read(&answer, &called).map_err(Into::into));
                self.shared.show(|view| {
                    if let Some(sketching) = view.sketch.as_mut().filter(|sketching| sketching.number == number) {
                        let came = Some(sketch.map(Arc::new).map_err(Into::into));
                        *sketching = Arc::new(Sketching { came, ..(**sketching).clone() });
                    }
                });
            }
        }
    }

    /// Has the chat model make a persona out of a character's card, or stops it.
    pub(super) fn sketch(&mut self, card: Option<&str>) -> library::Result<()> {
        self.call_off(|away| matches!(away.what, What::Sketch));
        let Some(card) = card else {
            self.sketched = None;
            self.shared.show(|view| view.sketch = None);
            return Ok(());
        };
        let begun = self.begin_sketch(card)?;
        let number = begun.as_ref().copied().unwrap_or_default();
        let sketching = Sketching { number, card: card.into(), came: begun.err().map(|why| Err(why.into())) };
        self.shared.show(|view| view.sketch = Some(Arc::new(sketching)));
        Ok(())
    }

    fn begin_sketch(&mut self, card: &str) -> library::Result<Result<u64, String>> {
        let Some(stock) = &self.stock else { return Ok(Err("There is no library open.".into())) };
        let Some(character) = stock.shelf.library.character(card)? else {
            return Ok(Err("This character's card isn't in your library any more.".into()));
        };
        let preset = stock.shelf.working.as_ref().map(|working| Arc::clone(working.preset()));
        let called = character.name().to_owned();
        // A chat nobody has begun, with nobody in it but the character: you are who they are to
        // become. Its id makes macros come out the same each time, so only the model differs.
        let chat = Chat { id: card.into(), character: card.into(), ..Chat::default() };
        let cast = Cast::alone(character, preset.clone());
        let scene = cast.scene(&chat, &stock.shelf.settings);
        let source = Source {
            name: called.clone(),
            description: scene.fill(&scene.environment.description, "description"),
            personality: scene.fill(&scene.environment.personality, "personality"),
            greeting: cast
                .character
                .as_ref()
                .map(|it| scene.fill(it.card.text("first_mes"), "greeting"))
                .unwrap_or_default(),
        };
        let model = match self.model_for(Job::Chat) {
            Ok(model) => model,
            Err(why) => return Ok(Err(why)),
        };
        let kept = self.sketched.take().filter(|sketched| sketched.card == card);
        let session = kept.map_or_else(|| Random::new().uuid(), |sketched| sketched.session);
        let preset = preset.unwrap_or_else(|| Arc::new(Preset::default()));
        let ask = Ask { preset: &preset, replies: 1, marks: &[], keep: Keep::default(), conversation: &session };
        let outgoing = model.ask(&sketch::ask(&source), &ask);
        self.sketched = Some(Sketched { card: card.into(), called, session: session.clone() });
        Ok(self.send_out(Errand::new("persona", model, outgoing), session, String::new(), What::Sketch))
    }
}

/// The card a persona was last made from.
pub(super) struct Sketched {
    card: String,
    called: String,
    session: String,
}
