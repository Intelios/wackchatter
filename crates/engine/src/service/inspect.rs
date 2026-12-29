//! Looking back at the replies of the chat on screen, and at what was sent for the last of them.
//!
//! Nothing here is worked out unless somebody is looking.

use std::sync::Arc;

use serde_json::Value;
use wackchatter_story::chat::Place;
use wackchatter_story::js;
use wackchatter_story::lore::Lore;
use wackchatter_story::tokens::Counter;

use crate::cast::Ready;
use crate::inspect::{Inspection, Known, Look, Sheet, Trace, turns};
use crate::model::Model;
use crate::open::{Open, Rows};
use crate::reply::{Asked, Writing};

/// How many replies keep what was sent for them. A prompt can be megabytes long, and nobody goes
/// back further than this to look at one.
const KEPT: usize = 10;

#[derive(Default)]
pub(super) struct Inspector {
    look: Option<Look>,
    /// The last few replies of all chats, the newest last.
    sent: Vec<Sent>,
    /// Another one for every change to them.
    version: u64,
    shown: Option<Shown>,
}

/// A reply of this session, with all that went into it.
struct Sent {
    chat: String,
    known: Known,
    ready: Arc<Ready>,
    model: Arc<Model>,
    counter: Arc<Counter>,
    /// Laid out once somebody looks.
    sheet: Option<Arc<Sheet>>,
}

/// What was worked out last, and from what.
struct Shown {
    rows: Rows,
    replaced: Option<String>,
    look: Look,
    version: u64,
    inspection: Arc<Inspection>,
}

impl Inspector {
    pub fn look(&mut self, look: Option<Look>) {
        self.look = look;
        if self.look.is_none() {
            self.shown = None;
        }
    }

    /// A reply was asked for.
    pub fn begin(&mut self, chat: &str, writing: &Writing, asked: &Asked, counter: &Arc<Counter>) {
        let known = Known {
            id: writing.id.as_str().into(),
            message: writing.place.as_ref().map(|place| match place {
                Place::New { id, .. } | Place::Instead { id, .. } => id.clone(),
                Place::Take { message } | Place::Further { message } => message.clone(),
            }),
            asked: writing.started,
            model: asked.model.id().into(),
            tokens: asked.ready.prompt.tokens,
            end: None,
        };
        self.sent.push(Sent {
            chat: chat.to_owned(),
            known,
            ready: Arc::clone(&asked.ready),
            model: Arc::clone(&asked.model),
            counter: Arc::clone(counter),
            sheet: None,
        });
        let over = self.sent.len().saturating_sub(KEPT);
        self.sent.drain(..over);
        self.version += 1;
    }

    /// It has ended. `trace` is what its take keeps, and `trouble` why it failed.
    pub fn end(&mut self, id: &str, trace: Option<&Value>, trouble: Option<&Arc<str>>) {
        if let Some(sent) = self.sent.iter_mut().find(|sent| *sent.known.id == *id)
            && let Some(trace) = trace.and_then(Trace::read)
        {
            sent.known.end = Some((trace, trouble.cloned()));
            self.version += 1;
        }
    }

    /// Forgets what was sent in a chat, or in all of them.
    pub fn forget(&mut self, chat: Option<&str>) {
        self.sent.retain(|sent| chat.is_some_and(|chat| sent.chat != chat));
        self.version += 1;
        self.shown = None;
    }

    /// What the lorebooks had to say to the last reply in a chat, as long as that is kept.
    pub fn lore(&self, chat: &str) -> Option<Arc<Lore>> {
        self.sent.iter().rfind(|sent| sent.chat == chat).map(|sent| Arc::clone(&sent.ready.lore))
    }

    /// What went into the reply with this id, as long as that is kept.
    pub fn request(&self, id: &str) -> Option<Arc<Ready>> {
        self.sent.iter().find(|sent| *sent.known.id == *id).map(|sent| Arc::clone(&sent.ready))
    }

    /// Everything there is to look at in this chat, if anybody is looking.
    pub fn view(&mut self, open: &Open) -> Option<Arc<Inspection>> {
        let look = self.look.as_ref()?;
        let replaced = match open.reply.as_ref().and_then(|reply| reply.place.as_ref()) {
            Some(Place::Instead { message, .. }) => Some(message.as_str()),
            _ => None,
        };
        let same = |shown: &&Shown| {
            Arc::ptr_eq(&shown.rows, open.rows())
                && (shown.replaced.as_deref(), &shown.look, shown.version) == (replaced, look, self.version)
                && *shown.inspection.chat == *open.chat.id
        };
        if let Some(shown) = self.shown.as_ref().filter(same) {
            return Some(Arc::clone(&shown.inspection));
        }
        let session: Vec<&Known> =
            self.sent.iter().filter(|sent| sent.chat == open.chat.id).map(|sent| &sent.known).collect();
        let mut inspection = Inspection {
            chat: open.chat.id.as_str().into(),
            look: look.clone(),
            turns: turns(&open.chat.messages, replaced, &session).into(),
            sheet: None,
        };
        let (look, replaced) = (look.clone(), replaced.map(str::to_owned));
        inspection.sheet = inspection.at(&look).map(|(_, one)| Arc::clone(&one.key)).and_then(|key| self.sheet(&key));
        let inspection = Arc::new(inspection);
        self.shown = Some(Shown {
            rows: Arc::clone(open.rows()),
            replaced,
            look,
            version: self.version,
            inspection: Arc::clone(&inspection),
        });
        Some(inspection)
    }

    /// What was sent for the reply with this id.
    fn sheet(&mut self, id: &Arc<str>) -> Option<Arc<Sheet>> {
        let at = self.sent.iter().position(|sent| sent.known.id == *id)?;
        if self.sent[at].sheet.is_none() {
            let (earlier, now) = (&self.sent[..at], &self.sent[at]);
            // Your own next message is asked for in another way, so there is nothing to compare.
            let before = earlier.iter().rfind(|sent| sent.chat == now.chat && sent.known.message.is_some());
            let raw = js::stringify_readable(&now.model.body(&now.ready.outgoing));
            let room = now.model.context();
            let sheet = Sheet::new(
                Arc::clone(id),
                (&*now.ready).into(),
                before.map(|sent| (&*sent.ready).into()),
                room,
                raw,
                &now.counter,
            );
            self.sent[at].sheet = Some(Arc::new(sheet));
        }
        self.sent[at].sheet.clone()
    }
}
