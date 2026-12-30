//! Who stands in the line, and how much room each of them has.

use std::sync::Arc;

use jiff::Timestamp;
use rune::{Cx, El, FocusGroupAxis, Live, col, row};
use wackchatter_engine::{ChatLine, Person, Speaker, State};
use wackchatter_story::random::Random;

use super::{Home, Moves, foot, ground, strip, welcome};
use crate::app::App;

/// Between two of them.
pub const GAP: f32 = 10.0;
/// How wide whoever is in front stands, and the least that is.
const LEAD: [f32; 2] = [452.0, 260.0];
/// A quarter of an hour.
const QUARTER: i64 = 15 * 60_000;
/// The least anybody else has.
const LEAST: f32 = 118.0;
/// From here on there is room for all that is said about somebody, whether they are pointed at or not.
const ROOMY: f32 = 230.0;
/// How many times as wide as the others an open one is.
const OPEN: f32 = 2.9;
/// More of them than this never have room.
const MOST: usize = 14;
/// Above the line, below it, and the least there is of it.
pub const ABOVE: f32 = 92.0;
const BELOW: f32 = 156.0;
const LOWEST: f32 = 220.0;

/// The chat last used with somebody.
#[derive(Clone, Debug, PartialEq)]
pub struct Last {
    pub id: String,
    /// What somebody called it, if they did.
    pub title: Option<String>,
    pub at: i64,
    pub messages: usize,
}

/// Somebody in the line.
#[derive(Clone, Debug, PartialEq)]
pub struct Guest {
    pub card: Arc<str>,
    pub who: Arc<Speaker>,
    /// Nobody, once their card is gone.
    pub person: Option<Arc<Person>>,
    /// Nothing, for somebody nobody has talked to.
    pub last: Option<Last>,
    pub chats: usize,
    pub state: State,
    /// What they said last, or what they say to anybody.
    pub said: Arc<str>,
}

impl Guest {
    pub fn key(&self) -> String {
        format!("guest {}", self.card)
    }

    fn stranger(person: &Arc<Person>) -> Self {
        Self {
            card: Arc::clone(&person.card),
            who: Arc::clone(&person.who),
            last: None,
            chats: 0,
            state: State::Quiet,
            said: Arc::clone(&person.hello),
            person: Some(Arc::clone(person)),
        }
    }
}

/// Everybody who was talked to, whoever it was last first, and after them those who weren't, the
/// newest first. `met` goes in front of all of them.
pub fn line(chats: &[ChatLine], people: &[Arc<Person>], met: Option<&str>) -> Vec<Guest> {
    let person = |card: &str| people.iter().find(|person| *person.card == *card);
    let mut line: Vec<Guest> = met.and_then(person).map(Guest::stranger).into_iter().collect();
    let first = line.len();
    for ChatLine { chat, character, state, said } in chats {
        if let Some(guest) = line[first..].iter_mut().find(|guest| *guest.card == *chat.character) {
            guest.chats += 1;
            if guest.state == State::Quiet {
                guest.state = *state;
            }
            continue;
        }
        let title = chat.title.trim();
        let last = Last {
            id: chat.id.clone(),
            title: (!title.is_empty() && title != "New chat").then(|| title.to_owned()),
            at: chat.modified,
            messages: chat.messages,
        };
        line.push(Guest {
            card: chat.character.as_str().into(),
            who: Arc::clone(character),
            person: person(&chat.character).cloned(),
            last: Some(last),
            chats: 1,
            state: *state,
            said: Arc::clone(said),
        });
    }
    if line.len() < MOST {
        let mut strangers: Vec<_> =
            people.iter().filter(|person| !line.iter().any(|guest| guest.card == person.card)).collect();
        strangers.sort_by_key(|person| std::cmp::Reverse(person.facts.modified));
        line.extend(strangers.into_iter().map(Guest::stranger));
    }
    line.truncate(MOST);
    line
}

/// Any one of these.
pub fn any<'a, T>(all: &'a [&'a T]) -> Option<&'a T> {
    Random::new().index(all.len()).map(|at| all[at])
}

/// How wide everybody stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub lead: f32,
    /// How many of the others have room.
    pub many: usize,
    /// How wide each is, how wide while another one is open, and how wide an open one is.
    pub each: f32,
    pub shut: f32,
    pub open: f32,
}

impl Fit {
    /// `many` others beside whoever is in front, in this much room.
    pub fn of(room: f32, many: usize) -> Self {
        let lead = (room / 2.0).clamp(LEAD[1], LEAD[0]);
        let rest = room - lead - GAP;
        let fit = ((rest + GAP) / (LEAST + GAP)).floor().max(0.0) as usize;
        let many = many.min(fit);
        if many == 0 {
            return Self { lead: room, many, each: 0.0, shut: 0.0, open: 0.0 };
        }
        let all = rest - GAP * (many - 1) as f32;
        let each = all / many as f32;
        if each >= ROOMY {
            return Self { lead, many, each, shut: each, open: each };
        }
        let share = all / ((many - 1) as f32 + OPEN);
        Self { lead, many, each, shut: share, open: share * OPEN }
    }

    /// There is room for all that is said about everybody.
    pub fn is_roomy(&self) -> bool {
        self.each >= ROOMY
    }
}

/// How tall the line is in a window that is this tall.
fn tall(window: f32) -> f32 {
    (window - ABOVE - BELOW).max(LOWEST)
}

/// The sizes of whoever is in front and of the others, with so many people in a window of this size.
#[cfg(any(debug_assertions, test))]
pub fn sizes([wide, high]: [f32; 2], many: usize) -> [[f32; 2]; 2] {
    let others = many.saturating_sub(1);
    let fit = Fit::of(super::side(wide).0, others.max(2));
    [[fit.lead, tall(high)], [fit.open, tall(high)]]
}

impl App {
    /// With nearly nobody there yet, this many ways to have more people stand with them.
    fn ways(&self) -> usize {
        match self.home.line.len() {
            0 => 0,
            many @ 1..3 => 4 - many,
            _ => 0,
        }
    }

    /// How wide everybody stands now.
    pub fn fit(&self) -> Fit {
        Fit::of(ground(self).0, self.home.line.len().saturating_sub(1) + self.ways())
    }
}

pub fn view(app: &App, cx: &Cx<App>) -> El {
    let (room, side) = ground(app);
    let tall = tall(cx.window_height());
    let line = &app.home.line;
    let (fit, ways) = (app.fit(), app.ways());
    // What was “just now” isn't for long.
    cx.wake_at_unix((Timestamp::now().as_millisecond() / QUARTER + 1) * QUARTER);
    // The pointer is in the menu then, and whoever it is about still stands open.
    let Home { asked, pointed, focused, .. } = &app.home;
    let open = asked.as_ref().or(pointed.as_ref()).or(focused.as_ref());
    let open = open.filter(|card| line.iter().skip(1).take(fit.many).any(|guest| guest.card == **card));

    // The window is dragged to another size, and they go along with it. Anything else they glide to.
    let resized = app.home.window.replace(app.window.get()) != app.window.get();
    let mut moves = app.home.moves.borrow_mut();
    let mut place = |key: &str, to: To| {
        let moves = match moves.get(key) {
            Some(moves) => moves,
            None => moves.entry(key.into()).or_insert_with(|| to.begin()),
        };
        to.send(moves, resized);
        strip::Bound::of(moves)
    };
    let lead = line.first().map(|guest| {
        let picture = strip::picture(app, guest, [fit.lead, tall]);
        let to = To { wide: fit.lead, open: true, lit: false, seen: picture.is_some() };
        strip::lead(app, guest, picture.as_ref(), place("in front", to), [fit.lead, tall])
    });
    let others = line.iter().skip(1).enumerate().map(|(n, guest)| {
        let (seen, is_open) = (n < fit.many, open == Some(&guest.card));
        let wide = match open {
            _ if !seen => 0.0,
            _ if is_open => fit.open,
            Some(_) => fit.shut,
            None => fit.each,
        };
        // Nobody reads a picture for somebody who isn't seen.
        let picture = if seen {
            strip::picture(app, guest, [fit.open, tall])
        } else {
            app.home.pictures.borrow().get(&guest.card).cloned()
        };
        let to = To {
            wide: if seen { wide + GAP } else { 0.0 },
            open: is_open || fit.is_roomy(),
            lit: is_open,
            seen: picture.is_some(),
        };
        let stands = strip::Stands { picture: picture.as_ref(), fit, tall, seen };
        strip::other(app, guest, place(&guest.card, to), &stands)
    });
    let others: Vec<El> = others.collect();
    let ways = welcome::beside(app, ways.min(fit.many.saturating_sub(others.len())), fit.each);
    let line = row()
        .key("line-up")
        .h(tall)
        .w(room)
        .focus_group()
        .focus_group_axis(FocusGroupAxis::Horizontal)
        .children(lead)
        .children(others)
        .children(ways);
    col().pl(side).pt(ABOVE).child(line).child(foot::tools(app, room)).child(foot::view(app, room))
}

/// Where a strip is going.
#[derive(Clone, Copy)]
struct To {
    wide: f32,
    /// All that is said about somebody can be read.
    open: bool,
    /// They are pointed at.
    lit: bool,
    /// Their picture is there.
    seen: bool,
}

impl To {
    /// In the order [`Moves`] has them.
    fn values(self) -> [f32; 6] {
        let part = |on: bool| f32::from(u8::from(on));
        [self.wide, part(self.open), part(!self.open), part(self.lit), part(self.seen), part(!self.seen)]
    }

    fn begin(self) -> Moves {
        let [wide, open, shut, lit, seen, bare] = self.values().map(Live::new);
        Moves { wide, open, shut, lit, seen, bare }
    }

    fn send(self, moves: &Moves, resized: bool) {
        let Moves { wide, open, shut, lit, seen, bare } = moves;
        for (live, value) in [wide, open, shut, lit, seen, bare].into_iter().zip(self.values()) {
            let _ = if resized { live.snap(value) } else { live.set(value) };
        }
    }
}

#[cfg(test)]
mod tests {
    use wackchatter_engine::Facts;
    use wackchatter_library::ChatSummary;

    use super::*;

    fn person(card: &str, modified: i64) -> Arc<Person> {
        let mut facts = Facts::default();
        facts.modified = Some(modified);
        let who = Arc::new(Speaker { name: card.to_uppercase(), ..Speaker::default() });
        Arc::new(Person {
            card: card.into(),
            who,
            intro: "".into(),
            hello: format!("I am {card}").into(),
            facts: Arc::new(facts),
            rating: None,
            crop: None,
            colors: Default::default(),
        })
    }

    fn chat(id: &str, with: &str, title: &str, state: State) -> ChatLine {
        let chat = ChatSummary {
            id: id.into(),
            character: with.into(),
            title: title.into(),
            created: 0,
            modified: 5,
            messages: 7,
            last: String::new(),
            reply: String::new(),
        };
        let character = Arc::new(Speaker { name: with.to_uppercase(), ..Speaker::default() });
        ChatLine { chat, character, state, said: format!("said in {id}").into() }
    }

    #[test]
    fn everybody_stands_there_once() {
        let people = [person("ada", 1), person("bo", 9), person("cy", 4), person("di", 6)];
        let chats = [
            chat("1", "cy", "New chat", State::Quiet),
            chat("2", "gone", "The end", State::Unread),
            chat("3", "cy", "Older", State::Writing),
        ];
        let all = line(&chats, &people, None);
        let cards: Vec<_> = all.iter().map(|guest| &*guest.card).collect();
        assert_eq!(cards, ["cy", "gone", "bo", "di", "ada"], "then the newest of those nobody has talked to");
        let cy = &all[0];
        assert_eq!((cy.chats, cy.state, &*cy.said), (2, State::Writing, "said in 1"));
        assert_eq!(cy.last.as_ref().map(|last| (&*last.id, &last.title)), Some(("1", &None)));
        assert!(all[1].person.is_none() && all[1].last.as_ref().unwrap().title.as_deref() == Some("The end"));
        assert_eq!((&*all[2].said, all[2].last.is_none()), ("I am bo", true));

        let all = line(&chats, &people, Some("ada"));
        let cards: Vec<_> = all.iter().map(|guest| &*guest.card).collect();
        assert_eq!(cards, ["ada", "cy", "gone", "bo", "di"]);
    }

    #[test]
    fn a_wider_window_has_more_of_them() {
        // As it was drawn: seven beside whoever is in front.
        let fit = Fit::of(1360.0, 20);
        assert_eq!((fit.lead, fit.many), (452.0, 7));
        assert!((fit.each - 119.7).abs() < 0.1 && (fit.open - 273.0).abs() < 0.5, "{fit:?}");
        for (room, many) in [(1840.0, 10), (1200.0, 5), (712.0, 2), (340.0, 0)] {
            let fit = Fit::of(room, 20);
            assert_eq!(fit.many, many, "in {room}");
            if many == 0 {
                assert_eq!(fit.lead, room);
                continue;
            }
            // Whoever is open, the line is as long.
            let gaps = GAP * many as f32;
            let one_open = fit.lead + gaps + fit.open + fit.shut * (many - 1) as f32;
            assert!((one_open - room).abs() < 0.01 && fit.shut <= fit.each && fit.each <= fit.open);
        }
        let few = Fit::of(1360.0, 2);
        assert!(few.is_roomy() && (few.each - 444.0).abs() < 0.1);
    }

    #[test]
    fn anybody_can_be_met() {
        assert_eq!(any::<u8>(&[]), None);
        assert_eq!(any(&[&1]), Some(&1));
        let all = [&1, &2, &3];
        assert!((0..200).filter(|_| any(&all) == Some(&3)).count() > 20);
    }
}
