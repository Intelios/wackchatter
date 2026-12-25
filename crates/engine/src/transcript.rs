//! A chat, ready to draw.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use wackchatter_library as library;
use wackchatter_story::chat::Message;
use wackchatter_story::js;
use wackchatter_story::lore::Lore;
use wackchatter_story::palette::SpeakerColors;
use wackchatter_story::prompt::Kind;
use wackchatter_story::scene::Shown;
use wackchatter_story::snippets::Snippet;

use crate::books::Drawn;
use crate::memory::{Remembered, Remembering};
use crate::pieces::{Pieces, cut_all};
use crate::portrait::Portrait;
use crate::sheet::{Notes, Reading};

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
    /// Their card, to look something up in.
    pub reading: Arc<Reading>,
    /// What their creator says about it, for whoever chooses a greeting.
    pub notes: Option<Arc<Notes>>,
    /// Who you are here, when you are somebody.
    pub persona: Option<Arc<Speaker>>,
    /// The persona's id.
    pub you: Option<Arc<str>>,
    /// Every message, the oldest first. One that is being written again isn't among them.
    pub rows: Arc<[Arc<Row>]>,
    pub live: Option<Arc<Live>>,
    /// The lorebooks it draws on, in the order they count.
    pub books: Arc<[Drawn]>,
    /// What they had to say to the last reply that was asked for since the app was started.
    pub lore: Option<Arc<Lore>>,
    /// What goes with every reply.
    pub guides: Arc<[Snippet]>,
    /// How far the summary has got that is being written. Nothing is said meanwhile.
    pub remembering: Option<Remembering>,
    /// What came of the last one.
    pub remembered: Option<Arc<Remembered>>,
    /// Why nothing can be sent.
    pub blocked: Option<Arc<str>>,
    /// How much of what was sent came out of the provider's cache, once one said so.
    pub cached: Option<Cached>,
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

/// How much of a chat's prompts its provider read from its cache. Only ever what it said itself: one
/// that says nothing isn't one that read none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cached {
    /// The last reply somebody said it of.
    pub last: Prompt,
    /// The last ten of them together, or as many as there are.
    pub lately: Prompt,
    pub replies: usize,
}

/// The tokens of a prompt, and how many of them came from the cache.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Prompt {
    pub prompt: u64,
    pub cached: u64,
}

impl Prompt {
    /// In whole percent.
    pub fn percent(self) -> u64 {
        (self.cached * 200 + self.prompt).checked_div(self.prompt * 2).unwrap_or(0).min(100)
    }

    fn of(message: &Message) -> Option<Self> {
        if message.yours {
            return None;
        }
        let swipe = message.current();
        let number = |value: Option<&serde_json::Value>| value.and_then(serde_json::Value::as_u64);
        let prompt = number(swipe.extra("prompt_tokens")).filter(|tokens| *tokens > 0)?;
        // 3.x wrote it into the trace first, and never when it was none.
        let traced = || number(swipe.extra("trace")?.get("cachedTokens"));
        Some(Self { prompt, cached: number(swipe.extra("cached_tokens")).or_else(traced)? })
    }
}

impl Cached {
    /// How many replies are looked back at.
    pub const LATELY: usize = 10;

    pub(crate) fn of(messages: &[Message]) -> Option<Self> {
        Self::over(messages.iter().rev().filter_map(Prompt::of).take(Self::LATELY))
    }

    /// The same for these, the latest first.
    pub(crate) fn over(mut lately: impl Iterator<Item = Prompt>) -> Option<Self> {
        let last = lately.next()?;
        let mut cached = Self { last, lately: last, replies: 1 };
        for Prompt { prompt, cached: read } in lately {
            cached.lately.prompt += prompt;
            cached.lately.cached += read;
            cached.replies += 1;
        }
        Some(cached)
    }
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
        provider: swipe
            .extra("api")
            .and_then(|api| api.as_str())
            .and_then(library::Kind::read)
            .map(library::Kind::name),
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
    use wackchatter_story::chat::Loose;

    #[test]
    fn only_what_a_provider_said_about_its_cache_counts() {
        let chat = |replies: &[serde_json::Value]| {
            let message = |extra: &serde_json::Value| {
                let yours = extra.get("yours").is_some();
                let (swipes, info) = (serde_json::json!(["Hm."]), serde_json::json!([{ "extra": extra }]));
                Message::read(Loose { yours, swipes, info, ..Loose::default() })
            };
            Cached::of(&replies.iter().map(message).collect::<Vec<_>>())
        };
        let reply = |prompt: u64, cached: u64| serde_json::json!({ "prompt_tokens": prompt, "cached_tokens": cached });
        assert_eq!(chat(&[serde_json::json!({ "prompt_tokens": 100 }), serde_json::json!({})]), None, "nobody said");
        let old = serde_json::json!({ "prompt_tokens": 50, "trace": { "cachedTokens": 25 } });
        let yours = serde_json::json!({ "prompt_tokens": 100, "cached_tokens": 100, "yours": true });
        let cached = chat(&[old, reply(100, 0), yours, reply(300, 299)]).unwrap();
        assert_eq!((cached.replies, cached.last.percent()), (3, 100));
        assert_eq!(cached.lately, Prompt { prompt: 450, cached: 324 });
        let many = chat(&vec![reply(10, 5); 30]).unwrap();
        assert_eq!((many.replies, many.lately.percent()), (10, 50));
        assert_eq!(Prompt { prompt: 10, cached: 99 }.percent(), 100, "no provider's word is taken for more");
    }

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
