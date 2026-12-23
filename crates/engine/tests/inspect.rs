//! Looking back at replies, from end to end.

mod common;

use std::sync::Arc;

use common::{Desk, KEY};
use serde_json::json;
use wackchatter_engine::inspect::{Inspection, Look, Outcome, Phase, Sign, Source, Tokens};
use wackchatter_engine::{Act, Command};
use wackchatter_library::sample::{FERRY_LOG, LAMP_ROOM};
use wackchatter_story::prompt::Kind;

fn inspect(desk: &Desk, look: Option<Look>) {
    desk.window.engine.send(Command::Inspect(look));
}

/// The replies, once they are so.
fn until(desk: &mut Desk, ready: impl Fn(&Inspection) -> bool) -> Arc<Inspection> {
    let ready = |inspection: &Option<Arc<Inspection>>| inspection.as_ref().is_some_and(|one| ready(one));
    desk.window.until(|view| ready(&view.inspection)).inspection.clone().unwrap()
}

fn newest(inspection: &Inspection) -> Option<Outcome> {
    inspection.at(&Look::Newest).map(|(_, one)| one.outcome)
}

#[test]
fn every_reply_can_be_looked_at() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    assert!(desk.window.view.inspection.is_none(), "nobody has asked");
    inspect(&desk, Some(Look::Newest));
    let before = until(&mut desk, |_| true);
    assert!(before.sheet.is_none(), "these are from another day");
    let numbered = |inspection: &Inspection| inspection.turns.iter().filter_map(|turn| turn.number).collect::<Vec<_>>();
    let count = before.turns.len();
    assert_eq!(numbered(&before), (1..=count).collect::<Vec<_>>());

    // One that is being written can be looked at from its start.
    desk.window.act(Act::Say("What does it say?".into()));
    let mut asked = desk.provider.asked();
    let live = until(&mut desk, |one| newest(one) == Some(Outcome::Live));
    let (turn, one) = live.at(&Look::Newest).unwrap();
    assert_eq!((turn.number, one.total, one.trace), (Some(count + 1), None, None));
    let key = Arc::clone(&one.key);
    let sheet = live.sheet.clone().unwrap();
    assert_eq!(sheet.of, key);
    assert_eq!(one.read, Some(Tokens { count: sheet.tokens as u64, guessed: true }));
    let history = sheet.blocks.iter().rfind(|block| block.history).unwrap();
    assert_eq!(
        (&*history.lines.last().unwrap().text, &*history.lines.last().unwrap().who),
        ("What does it say?", "Wren")
    );
    assert!(sheet.blocks.iter().any(|block| (&*block.name, block.source) == ("Main prompt", Source::Preset)));
    assert!(sheet.raw.contains("\n  \"model\": \"made/up\"") && !sheet.raw.contains(KEY), "{}", sheet.raw);

    // It goes by the same key once it is there.
    asked.think("Hm.");
    asked.say("\"Thank you.\"");
    asked.end("stop");
    let done = until(&mut desk, |one| newest(one) == Some(Outcome::Finished) && one.turns.len() == count + 1);
    let (_, one) = done.at(&Look::At(Arc::clone(&key))).unwrap();
    assert_eq!((one.take, one.model.as_deref()), (Some(0), Some("made/up-2")));
    assert_eq!(one.read, Some(Tokens { count: 1000, guessed: false }));
    assert_eq!(one.written, Some(Tokens { count: 40, guessed: false }));
    let phases: Vec<_> = one.phases().iter().map(|span| span.phase).collect();
    assert_eq!(phases, [Phase::Prompt, Phase::Waiting, Phase::Thinking, Phase::Writing]);
    assert!(Arc::ptr_eq(&sheet, done.sheet.as_ref().unwrap()), "it was laid out already");

    // The next one says what is different.
    desk.window.act(Act::Write { kind: Kind::Swipe, steer: "Shorter.".into() });
    let other = until(&mut desk, |one| newest(one) == Some(Outcome::Live));
    assert_eq!((other.turns.len(), other.turns.last().unwrap().tries.len()), (count + 1, 2));
    let sheet = other.sheet.clone().unwrap();
    assert!(
        sheet.changes.iter().any(|change| (change.sign, &*change.text) == (Sign::Came, "Guidance")),
        "{:?}",
        sheet.changes
    );
    // The one before can still be looked at.
    inspect(&desk, Some(Look::At(Arc::clone(&key))));
    until(&mut desk, |one| one.sheet.as_ref().is_some_and(|sheet| sheet.of == key));
    desk.provider.asked().refuse("400 Bad Request", "No such model.");
    let failed =
        until(&mut desk, |one| one.turns.last().unwrap().tries.len() == 2 && newest(one) != Some(Outcome::Live));
    let (turn, one) = failed.at(&Look::Newest).unwrap();
    assert_eq!(one.key, key, "the take on screen stands for all of them");
    let one = turn.tries.last().unwrap();
    assert_eq!((one.outcome, one.take), (Outcome::Failed, None));
    assert!(one.failure.as_ref().unwrap().contains("No such model."));

    // Another chat has its own, and closing it ends all of this.
    desk.window.chat(FERRY_LOG);
    let elsewhere = until(&mut desk, |one| *one.chat == *FERRY_LOG);
    assert!(elsewhere.sheet.is_none() && elsewhere.at(&Look::At(key)).is_none_or(|(_, one)| one.trace.is_none()));
    inspect(&desk, None);
    desk.window.until(|view| view.inspection.is_none());
}

#[test]
fn a_reply_that_took_the_place_of_another_leaves_it_as_a_try() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    inspect(&desk, Some(Look::Newest));
    let count = until(&mut desk, |_| true).turns.len();
    desk.window.act(Act::Say("Go on.".into()));
    let mut asked = desk.provider.asked();
    asked.say("Once there ");
    asked.end("stop");
    until(&mut desk, |one| one.turns.len() == count + 1 && newest(one) == Some(Outcome::Finished));
    desk.window.act(Act::Write { kind: Kind::Regenerate, steer: String::new() });
    let again = until(&mut desk, |one| newest(one) == Some(Outcome::Live));
    let mut asked = desk.provider.asked();
    let last: Vec<_> = again.turns.iter().skip(count).map(|turn| (turn.number, turn.main().take)).collect();
    assert_eq!(last, [(None, None), (Some(count + 1), None)], "its message is gone, and what was sent for it isn't");
    asked.say("Once more.");
    asked.end("stop");
    let done = until(&mut desk, |one| newest(one) == Some(Outcome::Finished));
    assert_eq!(done.turns.len(), count + 2);
}
