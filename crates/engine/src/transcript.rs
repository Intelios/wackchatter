//! A chat, ready to draw.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use wackchatter_story::chat::Message;
use wackchatter_story::js;
use wackchatter_story::palette::SpeakerColors;
use wackchatter_story::prompt::Kind;
use wackchatter_story::scene::Shown;
use wackchatter_story::snippets::Snippet;

use crate::pieces::{Pieces, cut_all};
use crate::portrait::Portrait;

/// A chat as it stands. Snapshots share everything that didn't change between them.
#[derive(Clone, Debug)]
pub struct Transcript {
    /// The chat's id.
    pub chat: Arc<str>,
    pub title: Arc<str>,
    /// Which card this is a chat with: its filename.
    pub card: Arc<str>,
    /// Who is on the cover and speaks every reply.
    pub character: Arc<Speaker>,
    /// One line about them, or nothing.
    pub intro: Arc<str>,
    /// Who you are here, when you are somebody.
    pub persona: Option<Arc<Speaker>>,
    /// The persona's id.
    pub you: Option<Arc<str>>,
    /// Every message, the oldest first. One that is being written again isn't among them.
    pub rows: Arc<[Arc<Row>]>,
    pub live: Option<Arc<Live>>,
    /// What goes with every reply.
    pub guides: Arc<[Snippet]>,
    /// Why nothing can be sent.
    pub blocked: Option<Arc<str>>,
    /// Why the last reply isn't there, or isn't whole.
    pub trouble: Option<Arc<str>>,
    /// Why what is on screen isn't on the disk.
    pub unsaved: Option<Arc<str>>,
    /// What a model last wrote for you to send.
    pub drafted: Option<Drafted>,
}

/// A reply that is being written.
#[derive(Clone, Debug)]
pub struct Live {
    /// Every reply has another.
    pub number: u64,
    pub kind: Kind,
    /// What there is of it, which goes behind the other rows. Your own next message is written for
    /// the composer, and has none.
    pub row: Option<Arc<Row>>,
    /// Your own next message, as far as it is written.
    pub draft: Option<Arc<str>>,
    /// A number for each piece of the row. It stays while the piece does, so that only what is new
    /// has to be laid out.
    pub marks: Arc<[u64]>,
    pub stage: Stage,
    /// How many words there are of what the stage is about.
    pub words: usize,
    /// Nobody wants to read it before it is finished.
    pub whole: bool,
    /// When it was asked for.
    pub since: Instant,
    /// The provider failed before any of it came, and is asked again.
    pub again: Option<Again>,
    /// The lore that went into it, by name.
    pub lore: Arc<[Arc<str>]>,
}

/// Another try at a reply that nothing had come of.
#[derive(Clone, Debug, PartialEq)]
pub struct Again {
    /// How often it was asked for with this one, and after how many it is given up.
    pub attempt: u32,
    pub of: u32,
    /// When this one goes off.
    pub at: Instant,
    /// What went wrong with the last, in words for whoever is waiting.
    pub why: Arc<str>,
}

impl Live {
    /// What has been written so far.
    pub fn text(&self) -> &str {
        self.row.as_ref().map(|row| &row.text).or(self.draft.as_ref()).map_or("", |text| text)
    }

    /// Whether there is nothing of it to read yet, or nobody wants to.
    pub fn is_silent(&self) -> bool {
        self.whole || self.row.as_ref().is_some_and(|row| row.text.is_empty() && row.reasoning.is_none())
    }
}

/// How far a reply has got.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Stage {
    #[default]
    Waiting,
    Thinking,
    Writing,
}

/// Something for the composer: your next message as a model would write it, or what you said when
/// nothing could be said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drafted {
    /// Tells one from the next.
    pub number: u64,
    pub text: Arc<str>,
}

/// Somebody who says things in a chat.
#[derive(Clone, Debug, Default)]
pub struct Speaker {
    pub name: String,
    pub portrait: Option<Arc<Portrait>>,
    pub colors: SpeakerColors,
}

impl PartialEq for Speaker {
    fn eq(&self, other: &Self) -> bool {
        // A picture is read once and shared, so the same one is the same place in memory. Every row
        // of a chat is compared by this.
        self.name == other.name
            && self.colors == other.colors
            && self.portrait.as_ref().map(Arc::as_ptr) == other.portrait.as_ref().map(Arc::as_ptr)
    }
}

/// One message.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: Arc<str>,
    /// Different whenever anything below is. A row that hasn't changed keeps its number, so
    /// whatever was made of it can be kept too.
    pub revision: u64,
    pub yours: bool,
    /// The name it was said under, which its speaker may have changed since.
    pub name: String,
    pub speaker: Arc<Speaker>,
    /// What is on screen: macros filled in, scripts run.
    pub text: Arc<str>,
    /// What is stored, which is what somebody edits.
    pub source: Arc<str>,
    /// What is on screen, as blocks to draw.
    pub pieces: Pieces,
    pub reasoning: Option<Reasoning>,
    /// Which take is showing, and how many there are.
    pub swipe: usize,
    pub swipes: usize,
    /// Set for a message that is shown and never sent.
    pub hidden: Option<HiddenBy>,
    pub ending: Option<Ending>,
    /// Milliseconds since 1970.
    pub sent: Option<i64>,
    pub model: Option<String>,
    /// What answered, in words.
    pub provider: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reasoning {
    pub text: Arc<str>,
    /// As it is stored.
    pub source: Arc<str>,
    pub pieces: Pieces,
    pub words: usize,
}

impl Reasoning {
    /// With the reading still to be done.
    pub(crate) fn new(text: String, source: &str) -> Self {
        let words = js::words(&text);
        let (text, source) = both(text, source);
        Self { words, text, source, pieces: Pieces::default() }
    }
}

/// What is shown and what is stored, which are the same nearly always.
fn both(shown: String, source: &str) -> (Arc<str>, Arc<str>) {
    let shown: Arc<str> = shown.into();
    let source = if *shown == *source { Arc::clone(&shown) } else { source.into() };
    (shown, source)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HiddenBy {
    Hand,
    Summary,
    Memory,
}

/// An ending that wasn't the reply's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    CutShort,
    Filtered,
}

/// Reads the markdown of every row, but for what its old one had read already.
pub(crate) fn read(rows: &mut [(Row, Option<&Arc<Row>>)]) {
    let mut unread = Vec::new();
    for (row, old) in &mut *rows {
        match old {
            Some(old) if old.text == row.text => row.pieces = Arc::clone(&old.pieces),
            _ => unread.push((Arc::clone(&row.text), row.yours)),
        }
        if let Some(reasoning) = &mut row.reasoning {
            match old.and_then(|old| old.reasoning.as_ref()) {
                Some(old) if old.text == reasoning.text => reasoning.pieces = Arc::clone(&old.pieces),
                _ => unread.push((Arc::clone(&reasoning.text), false)),
            }
        }
    }
    let mut read = cut_all(&unread).into_iter();
    // Whatever was read has at least one piece, and what wasn't has none.
    for (row, _) in rows {
        let pieces =
            std::iter::once(&mut row.pieces).chain(row.reasoning.as_mut().map(|reasoning| &mut reasoning.pieces));
        for (pieces, read) in pieces.filter(|pieces| pieces.is_empty()).zip(&mut read) {
            *pieces = read;
        }
    }
}

/// A number nothing else on screen has had.
pub(crate) fn unique() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub(crate) fn numbered(row: Row) -> Row {
    Row { revision: unique(), ..row }
}

pub(crate) fn row(message: &Message, shown: Shown, speaker: Arc<Speaker>) -> Row {
    let swipe = message.current();
    let (text, source) = both(shown.text, message.text());
    Row {
        id: message.id.as_str().into(),
        revision: 0,
        yours: message.yours,
        name: message.name.clone(),
        speaker,
        text,
        source,
        pieces: Pieces::default(),
        reasoning: shown.reasoning.map(|shown| Reasoning::new(shown, swipe.reasoning().unwrap_or_default())),
        swipe: message.selected(),
        swipes: message.swipes().len(),
        hidden: match message.hidden_by.as_deref() {
            _ if !message.hidden => None,
            None => Some(HiddenBy::Hand),
            Some("summary") => Some(HiddenBy::Summary),
            Some(_) => Some(HiddenBy::Memory),
        },
        ending: if swipe.cut_short() { Some(Ending::CutShort) } else { swipe.filtered().then_some(Ending::Filtered) },
        sent: milliseconds(swipe.sent()),
        model: swipe.model().map(str::to_owned),
        provider: match swipe.extra("api").and_then(|api| api.as_str()) {
            Some("openrouter") => Some("OpenRouter"),
            Some("custom") => Some("OpenAI-compatible"),
            _ => None,
        },
    }
}

/// A date as JavaScript writes one. Without a zone it means this one, and anything else is no date.
pub(crate) fn milliseconds(date: &str) -> Option<i64> {
    let at = date.parse::<Timestamp>().ok();
    let local = || Some(date.parse::<DateTime>().ok()?.to_zoned(TimeZone::system()).ok()?.timestamp());
    at.or_else(local).map(Timestamp::as_millisecond)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(milliseconds("2026-10-05T18:30:00.250Z"), Some(1_791_225_000_250));
        assert_eq!(milliseconds("2026-10-05T18:30:00+02:00"), Some(1_791_217_800_000));
        assert!(milliseconds("2026-10-05T18:30:00").is_some());
        for odd in ["", "yesterday", "June 5, 2024 3:04pm"] {
            assert_eq!(milliseconds(odd), None, "{odd}");
        }
    }
}
