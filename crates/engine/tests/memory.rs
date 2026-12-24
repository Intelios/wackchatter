//! What a chat remembers: its summary, and "Previously on…".

mod common;

use std::sync::Arc;

use common::{Asked, Desk};
use serde_json::{Value, json};
use wackchatter_engine::memory::{Kind, Memory, Recap, Remembered};
use wackchatter_engine::{Act, Command, Remember, Retell, Transcript};
use wackchatter_library::sample::{LAMP_ROOM, LONG};
use wackchatter_story::memory::{Change, Tick};
use wackchatter_story::prompt::Kind as Way;

fn remember(desk: &Desk, what: Remember) {
    desk.window.act(Act::Remember(what));
}

fn remembered(desk: &mut Desk, ready: impl Fn(&Remembered) -> bool) -> Arc<Remembered> {
    let chat = desk.window.until_chat(|chat| chat.remembered.as_ref().is_some_and(|it| ready(it)));
    chat.remembered.clone().unwrap()
}

/// The memory beside the chat, once it is what a test is after.
fn memory(desk: &mut Desk, ready: impl Fn(&Memory) -> bool) -> Arc<Memory> {
    desk.window.until(|view| view.memory.as_ref().is_some_and(|memory| ready(memory))).memory.clone().unwrap()
}

/// The classic one, for a chat of the made-up library that has none.
fn begin(chat: &str, settings: &Value) -> Desk {
    let desk = Desk::new(chat, settings);
    remember(&desk, Remember::With(Kind::Summary));
    desk.window.engine.send(Command::Memory(true));
    desk
}

fn read(asked: &Asked) -> String {
    asked.body["messages"][1]["content"].as_str().unwrap().to_owned()
}

fn reply(desk: &mut Desk, said: &str, answer: &str) {
    desk.window.act(Act::Say(said.into()));
    let mut asked = desk.provider.asked();
    asked.say(answer);
    asked.end("stop");
}

#[test]
fn a_summary_is_written_and_kept() {
    let summary = json!({ "auto": false, "temperature": 0.4, "topP": 0.9, "targetWords": 500 });
    let script = json!({ "id": "a", "scriptName": "a", "findRegex": "/<status>[^]*?<\\/status>|{{char}} waits/g",
        "replaceString": "", "placement": [2], "promptOnly": true, "substituteRegex": 1 });
    let mut desk = begin(LAMP_ROOM, &json!({ "summary": summary, "regexScripts": [script] }));
    let before = memory(&mut desk, |memory| memory.kind == Kind::Summary && memory.covers.fresh > 0);
    let all = before.covers.fresh;
    assert!(before.versions[0].text.is_empty() && before.covers.ticks.contains(&Tick::Out), "one of them is hidden");

    remember(&desk, Remember::Update);
    let mut asked = desk.provider.asked();
    let chat = desk.window.until_chat(|chat| chat.remembering.is_some());
    assert_eq!(chat.remembering.map(|it| (it.done, it.of)), Some((0, all)));
    let messages = asked.body["messages"].as_array().unwrap();
    assert_eq!((messages.len(), &asked.body["temperature"], &asked.body["top_p"]), (2, &json!(0.4), &json!(0.9)));
    assert!(asked.body.get("max_tokens").is_none(), "nobody holds it to a length");
    let told = messages[0]["content"].as_str().unwrap();
    assert!(told.contains("Stay under 500 words") && told.contains("between Wren and Mira Vale"), "{told}");
    let part = read(&asked);
    assert!(part.starts_with("<characters>\n## Mira Vale\n") && part.contains("There is no memory yet."), "{part}");
    assert!(!part.contains("<status>") && !part.contains("{{"), "{part}");

    // Nobody speaks while it is written. What was sent all the same comes back.
    desk.window.act(Act::Say("Wait!".into()));
    let chat = desk.window.until_chat(|chat| chat.drafted.is_some());
    assert_eq!((chat.drafted.as_ref().unwrap().text.as_ref(), chat.live.is_none()), ("Wait!", true));

    asked.say("## Facts\n- The lamp is lit.\n- It is *raining*.");
    asked.end("stop");
    let done = remembered(&mut desk, |_| true);
    assert_eq!((done.messages, done.anew, &done.trouble), (all, false, &None));
    let now = memory(&mut desk, |memory| memory.covers.inside == all);
    let version = &now.versions[0];
    assert_eq!((now.covers.fresh, version.holds, now.versions.len()), (0, Some(all), 1));
    assert_eq!(&*version.sections[0].lines[1].text, "It is raining.");
    assert!(now.covers.tokens > 5 && version.written.is_some());
    let stored = desk.stored_when(LAMP_ROOM, |chat| chat.metadata.contains_key("summary"));
    assert_eq!(stored.metadata["summary"]["covered"].as_array().unwrap().len(), all);

    // It goes into the next prompt, and what is said there is new.
    desk.window.act(Act::Say("And now?".into()));
    let mut asked = desk.provider.asked();
    assert!(asked.body.to_string().contains("[Summary: ## Facts"));
    asked.say("Now we wait.");
    asked.end("stop");
    let two = memory(&mut desk, |memory| memory.covers.fresh == 2);
    assert_eq!(two.covers.runs.last(), Some(&(Tick::New, 2)));

    // The next one goes on from there, and the last one can be had again.
    remember(&desk, Remember::Update);
    let mut asked = desk.provider.asked();
    let part = read(&asked);
    assert!(part.contains("<memory_so_far>\n## Facts\n- The lamp is lit."), "{part}");
    assert!(part.contains("<new_chat>\nWren: And now?\n\nMira Vale: Now we wait.\n</new_chat>"), "{part}");
    asked.say("## Facts\n- The lamp is lit and warm.\n- It is *raining*.\n- They wait.");
    asked.end("stop");
    let now = memory(&mut desk, |memory| memory.versions.len() == 2 && memory.covers.fresh == 0);
    let changes: Vec<Option<Change>> = now.versions[0].sections[0].lines.iter().map(|line| line.change).collect();
    assert_eq!(changes, [Some(Change::Changed), None, Some(Change::New)]);
    remember(&desk, Remember::Undo);
    let back = memory(&mut desk, |memory| memory.versions.len() == 1);
    assert_eq!((back.versions[0].holds, back.covers.fresh), (Some(all), 2));

    // Whatever a person writes counts as it stands.
    remember(&desk, Remember::Write("The lamp went out.".into()));
    let mine = memory(&mut desk, |memory| &*memory.versions[0].text == "The lamp went out.");
    assert_eq!(mine.versions[0].holds, Some(all));
    let log = desk.usage();
    let summaries: Vec<&Value> = log.iter().filter(|one| one["feature"] == "summary").collect();
    assert_eq!((summaries.len(), &summaries[0]["character"]), (2, &json!("Mira Vale.png")));
}

#[test]
fn a_long_chat_goes_in_as_it_fits_and_leaves_the_prompt() {
    let settings = json!({
        "summary": { "auto": false, "hideCovered": true, "keepMessages": 10 },
        "models": { "summary": { "connectionId": "here", "modelId": "qwen-max" } }
    });
    let mut desk = begin(LONG, &settings);
    let all = memory(&mut desk, |memory| memory.covers.fresh > 0).covers.fresh;
    remember(&desk, Remember::Update);
    desk.window.until_chat(|chat| chat.remembering.is_some());
    let (mut parts, mut last) = (0, 0);
    loop {
        let mut asked = desk.provider.asked();
        parts += 1;
        assert_eq!(asked.body["model"], "qwen-max");
        let size = asked.body.to_string().len();
        assert!(size < 120_000, "it was asked to read more than it can: {size}");
        assert_eq!(read(&asked).contains(&format!("Part {}.", parts - 1)), parts > 1);
        asked.say(&format!("Part {parts}."));
        asked.end("stop");
        let chat: Arc<Transcript> = desk.window.until_chat(|chat| chat.remembering.is_none_or(|it| it.done > last));
        match chat.remembering {
            Some(it) if it.done < it.of => last = it.done,
            _ => break,
        }
    }
    assert!(parts > 2, "{parts}");
    let now = memory(&mut desk, |memory| memory.covers.hidden > 0);
    assert_eq!((now.covers.hidden, now.covers.inside, now.covers.cut), (all - 10, all, now.covers.ticks.len() - 10));
    assert!(now.covers.spares > 1_000);
    assert_eq!(now.versions.len(), 1, "the parts of one summary are no versions of it");

    // It can read them all the same when it begins again.
    remember(&desk, Remember::Anew);
    let asked = desk.provider.asked();
    let part = read(&asked);
    assert!(part.contains("There is no memory yet."));
    assert_eq!(desk.window.until_chat(|chat| chat.remembering.is_some()).remembering.unwrap().of, all);
    remember(&desk, Remember::Stop);
    let stopped = remembered(&mut desk, |it| it.anew);
    assert_eq!((stopped.messages, &stopped.trouble), (0, &None));
    assert!(asked.hung_up());
    let kept = memory(&mut desk, |memory| memory.versions[0].text.starts_with("Part"));
    assert_eq!(kept.covers.inside, all, "nothing is lost by stopping");
}

#[test]
fn it_is_written_by_itself_once_enough_is_new() {
    let settings = json!({ "summary": { "auto": true, "autoAfter": 5 } });
    let mut desk = begin(LAMP_ROOM, &settings);
    // Opening a chat with a long past costs nobody anything.
    memory(&mut desk, |memory| memory.covers.fresh > 5);
    assert!(desk.provider.is_idle());
    reply(&mut desk, "Hello?", "Hello.");
    let asked = desk.provider.asked();
    assert!(read(&asked).contains("<new_chat>"), "it began by itself");
    asked.refuse("401 Unauthorized", "Who are you?");
    let failed = remembered(&mut desk, |it| it.trouble.is_some());

    // It was refused, and nobody asks again by themselves.
    reply(&mut desk, "Still there?", "Still here.");
    desk.window
        .until_chat(|chat| chat.live.is_none() && chat.rows.last().is_some_and(|row| &*row.text == "Still here."));
    desk.window.act(Act::Write { kind: Way::Swipe, steer: String::new() });
    let mut asked = desk.provider.asked();
    assert!(asked.body["messages"].as_array().unwrap().len() > 2, "this is a reply");
    asked.say("I am.");
    asked.end("stop");
    desk.window.until_chat(|chat| chat.live.is_none() && chat.rows.last().is_some_and(|row| &*row.text == "I am."));
    remember(&desk, Remember::Update);
    let mut asked = desk.provider.asked();
    asked.say("It rains.");
    asked.end("stop");
    let done = remembered(&mut desk, |it| it.number != failed.number);
    assert_eq!(done.trouble, None);
}

#[test]
fn a_chat_is_told_again() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({ "revealReplies": "live" }));
    let recap = |desk: &mut Desk, ready: &dyn Fn(&Recap) -> bool| -> Arc<Recap> {
        desk.window.until(|view| view.recap.as_ref().is_some_and(|recap| ready(recap))).recap.clone().unwrap()
    };
    let tell = |desk: &mut Desk| {
        desk.window.engine.send(Command::Recap(Retell::Tell(LAMP_ROOM.into())));
        recap(desk, &|recap| recap.ended.is_none());
    };
    tell(&mut desk);
    let mut asked = desk.provider.asked();
    let messages = asked.body["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2);
    assert!(messages[0]["content"].as_str().unwrap().starts_with("You are writing a \"Previously on…\""));
    asked.say("You came by boat. ");
    recap(&mut desk, &|recap| &*recap.text == "You came by boat.");
    asked.say("It was late.");
    asked.end("stop");
    let done = recap(&mut desk, &|recap| recap.ended.is_some());
    assert_eq!((&*done.text, done.ended.clone(), done.dropped), ("You came by boat. It was late.", Some(Ok(())), 0));

    // Whatever there is of it stays when that is enough.
    tell(&mut desk);
    let mut asked = desk.provider.asked();
    asked.say("You came");
    recap(&mut desk, &|recap| &*recap.text == "You came");
    desk.window.engine.send(Command::Recap(Retell::Stop));
    let stopped = recap(&mut desk, &|recap| recap.ended.is_some());
    assert_eq!((&*stopped.text, stopped.ended.clone()), ("You came", Some(Ok(()))));
    assert!(asked.hung_up());

    tell(&mut desk);
    desk.provider.asked().refuse("401 Unauthorized", "Who are you?");
    assert!(recap(&mut desk, &|recap| recap.ended.is_some()).ended.as_ref().unwrap().is_err());
    desk.window.engine.send(Command::Recap(Retell::Close));
    desk.window.until(|view| view.recap.is_none());
    assert_eq!(desk.usage()[0]["feature"], "recap");
}
