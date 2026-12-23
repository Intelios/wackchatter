//! Chats as long as you like, the same every time.
//!
//! Sizes follow real ones: a reply is around 1,900 characters over six paragraphs, with six quotes,
//! some of it in italics, a status tag that a script hides, and its thinking attached. Yours are a
//! line or two.

use serde_json::json;
use wackchatter_story::chat::{Chat, Message, Sender, Swipe};
use wackchatter_story::random::Random;

use super::{START, chat, date};

const WHO: &[&str] = &["Orsolya", "the mate", "the ferry", "the old bell", "somebody below", "the harbour", "the fog"];
const DID: &[&str] = &[
    "leans on the rail",
    "counts the lights again",
    "says nothing for the length of a wave",
    "turns the collar up",
    "wipes the brass with one sleeve",
    "keeps an eye on the water",
    "lets the rope run out",
    "hums the first half of a tune and stops",
    "listens, head on one side",
];
const HOW: &[&str] = &[
    "without hurrying",
    "as if it had been decided years ago",
    "in the way of people who have done it ten thousand times",
    "the light sliding off the wet deck",
    "while the engine grumbles underfoot",
    "and the wind takes the rest of it",
    "one hand flat on the wheelhouse door",
    "with the tide turning under the keel",
];
const SAID: &[&str] = &[
    "Nobody whistles on this boat.",
    "That buoy was on the other side yesterday.",
    "Hold this. No, the *other* end.",
    "I've been late every night for eleven years, and we have never once missed the tide.",
    "You can sleep when we're tied up.",
    "It isn't lost. It's just not where I put it.",
    "Ask me again when we can see the lamp.",
    "Salt gets into everything, letters included.",
    "Well, somebody rang it.",
    "Two more, then the point, then home.",
    "Do you hear that? No? Good.",
    "There's soup, if you're not particular about soup.",
];
const TAG: &[&str] =
    &["she says", "says the mate", "comes the answer", "she adds, softer", "someone calls down", "and that's that"];
const YOURS: &[&str] = &[
    "I take the rope. \"Like this?\"",
    "\"How far is the point?\" I ask, not really wanting the answer.",
    "*I pull the blanket round my shoulders and look for the lamp.*",
    "\"You said that yesterday.\"",
    "I sit down on the coil and count buoys. \"Four. Weren't there five?\"",
    "\"Tell me about the year the bell went missing,\" I say, because it is a long way still and she likes telling it.",
];
const THOUGHT: &[&str] = &[
    "The scene is slowing down, which suits the crossing.",
    "Keep the captain gruff but warm.",
    "The bell came up earlier, so it can come back here.",
    "They asked a direct question. Answer it, but sideways.",
    "Two or three short paragraphs and a line of dialogue to end on.",
    "Don't resolve the missing buoy yet.",
];

struct Writer(Random);

impl Writer {
    fn pick(&mut self, from: &[&'static str]) -> &'static str {
        self.0.index(from.len()).map_or("", |i| from[i])
    }

    fn chance(&mut self, of_one: f64) -> bool {
        self.0.unit() < of_one
    }

    fn sentence(&mut self) -> String {
        let (who, did, how) = (self.pick(WHO), self.pick(DID), self.pick(HOW));
        let mut text = format!("{who} {did}, {how}.");
        if let Some(first) = text.get(..1).map(str::to_uppercase) {
            text.replace_range(..1, &first);
        }
        text
    }

    fn paragraph(&mut self) -> String {
        let mut parts: Vec<String> = Vec::new();
        for _ in 0..self.0.index(3).unwrap_or(0) + 3 {
            if self.chance(0.45) {
                parts.push(format!("\"{}\" {}.", self.pick(SAID).trim_end_matches('.'), self.pick(TAG)));
            } else {
                parts.push(self.sentence());
            }
        }
        let text = parts.join(" ");
        // A whole paragraph in italics is how a lot of models write what happens.
        if self.chance(0.12) && !text.contains(['*', '"']) { format!("*{text}*") } else { text }
    }

    fn reply(&mut self) -> String {
        let mut parts = Vec::new();
        if self.chance(0.6) {
            parts.push(format!("<status>\nWind: {} | Tide: {}\n</status>", self.pick(HOW), self.pick(DID)));
        }
        for _ in 0..self.0.index(5).unwrap_or(0) + 4 {
            parts.push(self.paragraph());
        }
        if self.chance(0.02) {
            parts.push(format!("- {}\n- {}\n- **{}**", self.sentence(), self.sentence(), self.sentence()));
        }
        parts.push(format!("\"{}\"", self.pick(SAID)));
        parts.join("\n\n")
    }

    fn thinking(&mut self) -> String {
        let lines: Vec<_> = (0..self.0.index(16).unwrap_or(0) + 12).map(|_| self.pick(THOUGHT)).collect();
        lines.chunks(4).map(|lines| lines.join(" ")).collect::<Vec<_>>().join("\n\n")
    }
}

pub fn watch(id: &str, title: &str, character: &str, count: usize) -> Chat {
    let name = character.trim_end_matches(".png");
    let mut writer = Writer(Random::seeded(0x1a4b));
    // Its own chance, so that the words stay what they are whatever becomes of the times.
    let mut clock = Random::seeded(0x71e5);
    let messages = (0..count)
        .map(|i| {
            let sent = date(START + 60_000 * i64::try_from(i).unwrap_or(0));
            if i % 2 == 1 {
                let mut message = Message::new(format!("m{i}"), "Sam", true, Swipe::new(writer.pick(YOURS), sent));
                message.sender = Sender::Persona("sam".into());
                return message;
            }
            let mut swipe = |writer: &mut Writer| {
                let mut swipe = Swipe::new(writer.reply(), sent.clone());
                swipe.set_extra("model", "anthropic/claude-opus-5.6");
                swipe.set_extra("token_count", 430);
                swipe.set_extra("reasoning", writer.thinking());
                time(&mut swipe, i, count, &mut clock);
                swipe
            };
            let mut message = Message::new(format!("m{i}"), name, false, swipe(&mut writer));
            if writer.chance(0.06) {
                message.push(swipe(&mut writer));
            }
            message
        })
        .collect();
    chat(id, title, character, "sam", messages)
}

/// Writes down how long a reply took, as a large model takes. The first third of a chat is from
/// before anybody kept more than its start and its end.
fn time(swipe: &mut Swipe, at: usize, count: usize, clock: &mut Random) {
    let mut between = |least: f64, most: f64| (least + (most - least) * clock.unit()).round();
    let sent = between(30.0, 90.0);
    let lore = between(2.0, 14.0);
    // Now and then one takes its time.
    let slow = if between(0.0, 100.0) < 4.0 { 4.0 } else { 1.0 };
    let thinking = sent + between(600.0, 2600.0) * slow;
    let writing = thinking + between(3000.0, 16_000.0) * slow;
    let tokens = (swipe.text.len() as f64 / 4.2).round();
    let mut end = writing + (tokens / between(55.0, 90.0) * 1000.0).round();
    let fate = between(0.0, 100.0);
    let outcome = if fate < 3.0 { "stopped" } else { "finished" };
    if outcome == "stopped" {
        end = writing + (end - writing) / 2.0;
    }
    let start = START + 60_000 * i64::try_from(at).unwrap_or(0);
    swipe.info.insert("gen_started".into(), date(start).into());
    swipe.info.insert("gen_finished".into(), date(start + end as i64).into());
    if at < count / 3 {
        return;
    }
    let prompt = 9_000.0 + 460.0 * at as f64;
    let whole = |number: f64| number.round() as u64;
    let cached = if fate > 94.0 { 0 } else { whole(prompt * 0.96) };
    swipe.set_extra("prompt_tokens", whole(prompt));
    swipe.set_extra("cached_tokens", cached);
    swipe.set_extra("token_count", whole(tokens));
    swipe.set_extra("usage_reported", true);
    let mut trace = json!({
        "sent": whole(sent), "lore": { "ms": whole(lore), "fired": whole(between(0.0, 6.0)) },
        "thinking": whole(thinking), "writing": whole(writing), "end": whole(end), "outcome": outcome,
        "thinkingTokens": whole((writing - thinking) / 1000.0 * 62.0),
    });
    if cached > 0 {
        trace["cachedTokens"] = cached.into();
    }
    swipe.set_extra("trace", trace);
}
