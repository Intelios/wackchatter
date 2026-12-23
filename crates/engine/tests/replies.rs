//! Replies from end to end: what the window asks for, what a provider is sent, and what is on the
//! disk afterwards.

mod common;

use std::sync::Arc;

use common::{Desk, KEY, change};
use serde_json::{Value, json};
use wackchatter_engine::{Act, Command, Ending, Stage, State};
use wackchatter_library::sample::{FERRY_LOG, LAMP_ROOM, LONG_EVENINGS};
use wackchatter_story::chat::Chat;
use wackchatter_story::prompt::Kind;

fn say(text: &str) -> Act {
    Act::Say(text.into())
}

fn write(kind: Kind) -> Act {
    Act::Write { kind, steer: String::new() }
}

/// The details of the last message's showing take, once so many messages are on the disk.
fn details(desk: &Desk, chat: &str, count: usize) -> Value {
    let stored = desk.stored_when(chat, |chat| chat.messages.len() == count);
    stored.messages[count - 1].current().info.get("extra").cloned().unwrap_or_default()
}

#[test]
fn a_message_and_its_reply() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let count = desk.window.view.chat.as_ref().unwrap().rows.len();
    desk.window.act(say("  {{char}}, it's me. {{setvar::knocks::3}}\n"));

    let mut asked = desk.provider.asked();
    assert_eq!(asked.last("user"), "Mira Vale, it's me.");
    assert_eq!((&asked.body["model"], &asked.body["stream"]), (&json!("made/up"), &json!(true)));
    assert!(asked.body.get("max_tokens").is_none() && asked.body.get("max_completion_tokens").is_none());
    assert!(asked.head.contains(&format!("Bearer {KEY}")), "{}", asked.head);

    // Your message is there at once, and the reply is being waited for.
    let chat = desk.window.until_chat(|chat| chat.live.is_some());
    let (yours, live) = (chat.rows.last().unwrap(), chat.live.clone().unwrap());
    assert!(yours.yours && &*yours.text == "Mira Vale, it's me.");
    assert_eq!((chat.rows.len(), live.stage, live.words), (count + 1, Stage::Waiting, 0));
    let row = live.row.as_ref().unwrap();
    assert_eq!((&*row.name, &*row.text, row.swipes), ("Mira Vale", "", 1));
    assert_eq!(desk.stored(LAMP_ROOM).messages.len(), count + 1, "it was kept before anybody was asked");
    assert_eq!(desk.stored(LAMP_ROOM).metadata["variables"], json!({ "knocks": 3 }));

    asked.think("She knocks ");
    asked.think("three times.");
    let live = desk.window.until_chat(|chat| chat.live.as_ref().is_some_and(|live| live.words == 4)).live.clone();
    assert_eq!(live.unwrap().stage, Stage::Thinking);

    asked.say("*She lifts the lamp.*\n\n\"You");
    asked.say("'re late.\"");
    let said = "*She lifts the lamp.*\n\n\"You're late.\"";
    let chat = desk.window.until_chat(|chat| {
        chat.live.as_ref().is_some_and(|live| live.row.as_ref().is_some_and(|row| &*row.text == said))
    });
    let live = chat.live.clone().unwrap();
    assert_eq!((live.stage, live.words, live.marks.len()), (Stage::Writing, 6, 1));
    assert_eq!(live.row.as_ref().unwrap().reasoning.as_ref().unwrap().words, 4);
    assert!(desk.window.view.chats[0].state == State::Writing && desk.window.view.chats[0].chat.id == LAMP_ROOM);

    asked.end("stop");
    let chat = desk.window.until_chat(|chat| chat.live.is_none());
    let row = chat.rows.last().unwrap();
    assert_eq!((chat.rows.len(), &*row.text, row.ending), (count + 2, said, None));
    assert_eq!((&*row.id, row.model.as_deref()), (&*live.row.as_ref().unwrap().id, Some("made/up-2")));
    assert!(chat.trouble.is_none() && chat.unsaved.is_none());

    desk.window.until(|view| view.chats[0].state == State::Quiet && view.chats[0].chat.messages == count + 2);
    let details = details(&desk, LAMP_ROOM, count + 2);
    let expected = json!({
        "api": "custom", "model": "made/up-2", "connection_id": "here", "preset_id": LONG_EVENINGS,
        "prompt_tokens": 1000, "cached_tokens": 900, "reasoning": "She knocks three times.", "token_count": 40,
        "usage_reported": true,
    });
    for (key, value) in expected.as_object().unwrap() {
        assert_eq!(&details[key], value, "{key}");
    }
    let trace = &details["trace"];
    let moments = ["sent", "thinking", "writing", "end"].map(|key| trace[key].as_u64().unwrap());
    assert!(moments.is_sorted(), "{trace}");
    assert_eq!(
        (&trace["outcome"], &trace["thinkingTokens"], &trace["cachedTokens"]),
        (&json!("finished"), &json!(12), &json!(900))
    );

    let usage = desk.usage();
    assert_eq!(usage.len(), 1);
    let expected = json!({
        "v": 2, "session_id": LAMP_ROOM, "character": "Mira Vale.png", "feature": "chat", "outcome": "completed",
        "provider": "custom", "provider_name": "Here", "model": "made/up-2", "input_tokens": 100,
        "output_tokens": 40, "reasoning_tokens": 12, "cache_read_tokens": 900, "cache_write_tokens": 0,
        "estimated": false, "aborted": false, "id": details["generation_id"],
    });
    for (key, value) in expected.as_object().unwrap() {
        assert_eq!(&usage[0][key], value, "{key}");
    }
    let log = usage[0].to_string();
    assert!(!log.contains("lifts") && !log.contains(KEY) && !log.contains("127.0.0.1"), "{log}");
}

#[test]
fn stopping_keeps_what_there_is() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    desk.window.act(say("Go on."));
    let mut asked = desk.provider.asked();
    asked.say("Once there ");
    desk.window.until_chat(|chat| chat.live.as_ref().is_some_and(|live| live.stage == Stage::Writing));
    desk.window.act(Act::Stop);
    let chat = desk.window.until_chat(|chat| chat.live.is_none() && chat.rows.last().is_some_and(|row| !row.yours));
    let row = chat.rows.last().unwrap();
    assert_eq!((&*row.text, row.ending), ("Once there ", Some(Ending::CutShort)));
    assert!(chat.trouble.is_none(), "whoever stopped it knows why");
    assert!(asked.hung_up());

    let details = details(&desk, LAMP_ROOM, chat.rows.len());
    assert_eq!((&details["truncated"], &details["trace"]["outcome"]), (&json!(true), &json!("stopped")));
    assert_eq!((&details["model"], &details["preset_id"]), (&json!("made/up-2"), &json!(LONG_EVENINGS)));
    assert!(details.get("finish_reason").is_none() && details.get("usage_reported").is_none());
    let usage = &desk.usage()[0];
    assert_eq!(
        (&usage["outcome"], &usage["aborted"], &usage["estimated"]),
        (&json!("cancelled"), &json!(true), &json!(true))
    );
    assert!(usage["input_tokens"].as_u64().unwrap() > 100, "what was sent is counted here when nobody else did");
}

#[test]
fn a_reply_that_never_came_leaves_nothing_behind() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    desk.window.act(say("Hello?"));
    desk.provider.asked().refuse("400 Bad Request", "No such model.");
    let chat = desk.window.until_chat(|chat| chat.trouble.is_some());
    assert!(chat.trouble.as_ref().unwrap().contains("No such model."), "{:?}", chat.trouble);
    assert!(chat.live.is_none() && chat.rows.last().unwrap().yours);
    assert!(desk.usage().is_empty(), "nothing was used");

    // Trying again asks for the same.
    desk.window.act(write(Kind::Send));
    let mut asked = desk.provider.asked();
    assert_eq!(asked.last("user"), "Hello?");
    assert!(desk.window.until_chat(|chat| chat.live.is_some()).trouble.is_none());
    asked.say("  ");
    asked.end("stop");
    let chat = desk.window.until_chat(|chat| chat.trouble.is_some());
    assert_eq!(
        (chat.trouble.as_deref(), chat.rows.last().unwrap().yours),
        (Some("The model sent an empty reply."), true)
    );
}

#[test]
fn a_provider_that_fails_before_it_begins_is_asked_again() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    desk.window.act(say("Hello?"));
    let asked = desk.provider.asked();
    let sent = asked.body.clone();
    asked.busy(1);
    let chat = desk.window.until_chat(|chat| chat.live.as_ref().is_some_and(|live| live.again.is_some()));
    let again = chat.live.as_ref().unwrap().again.clone().unwrap();
    assert_eq!((again.attempt, chat.trouble.is_none(), again.why.contains("Overloaded.")), (2, true, true));
    let asked = desk.provider.asked();
    assert_eq!(asked.body, sent, "the same is asked for");
    asked.busy(0);
    let mut asked = desk.provider.asked();
    asked.say("Here.");
    asked.end("stop");
    let chat = desk.window.until_chat(|chat| chat.live.is_none() && !chat.rows.last().unwrap().yours);
    assert_eq!((&*chat.rows.last().unwrap().text, chat.trouble.is_none()), ("Here.", true));
    let trace = details(&desk, LAMP_ROOM, chat.rows.len())["trace"].clone();
    assert_eq!(trace["tries"], 3);
    // Waiting for the provider to recover isn't the time the model took.
    let usage = desk.usage();
    let first = |of: &serde_json::Value, key: &str| of[key].as_u64().unwrap();
    assert_eq!(usage.len(), 1);
    assert!(first(&trace, "writing") >= 1000 && first(&usage[0], "ttft_ms") < 1000, "{trace} {}", usage[0]);

    // Once some of it is there, asking again would write it twice.
    desk.window.act(say("And then?"));
    let mut asked = desk.provider.asked();
    asked.say("Then");
    desk.window.until_chat(|chat| chat.live.as_ref().is_some_and(|live| live.words == 1));
    asked.send(&json!({ "error": { "code": 503, "message": "Overloaded." } }));
    drop(asked);
    let chat = desk.window.until_chat(|chat| chat.live.is_none());
    assert_eq!((&*chat.rows.last().unwrap().text, chat.trouble.is_some()), ("Then", true));
    assert!(desk.provider.is_idle());

    // It can be stopped while it waits.
    desk.window.act(say("Again?"));
    desk.provider.asked().busy(30);
    desk.window.until_chat(|chat| chat.live.as_ref().is_some_and(|live| live.again.is_some()));
    desk.window.act(Act::Stop);
    let chat = desk.window.until_chat(|chat| chat.live.is_none());
    assert!(chat.rows.last().unwrap().yours && chat.trouble.is_none() && desk.provider.is_idle());
}

#[test]
fn another_take() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let before = desk.stored(LAMP_ROOM);
    let last = before.messages.last().unwrap().clone();
    assert!(!last.yours);
    let count = before.messages.len();

    desk.window.act(write(Kind::Swipe));
    let asked = desk.provider.asked();
    assert_ne!(asked.last("assistant"), last.text(), "it isn't shown what it said before");
    // While it is written it takes the other one's place on screen, and nothing on the disk.
    let chat = desk.window.until_chat(|chat| chat.live.is_some());
    let row = chat.live.as_ref().unwrap().row.clone().unwrap();
    assert_eq!((chat.rows.len(), &*row.id), (count - 1, last.id.as_str()));
    assert_eq!((row.swipe, row.swipes), (last.swipes().len(), last.swipes().len() + 1));
    assert_eq!(desk.stored(LAMP_ROOM).messages, before.messages);

    // Nobody else changes it meanwhile.
    desk.window.act(Act::Remove(row.id.clone()));
    desk.window.act(Act::Edit { message: row.id.clone(), text: "Mine now.".into() });
    asked.refuse("400 Bad Request", "Not this one.");
    let chat = desk.window.until_chat(|chat| chat.live.is_none());
    assert_eq!((chat.rows.len(), &*chat.rows[count - 1].id), (count, last.id.as_str()));
    assert_eq!(desk.stored(LAMP_ROOM).messages, before.messages);

    desk.window.act(write(Kind::Swipe));
    let mut asked = desk.provider.asked();
    asked.say("Another way.");
    asked.end("length");
    let chat = desk.window.until_chat(|chat| chat.live.is_none() && chat.rows.last().unwrap().swipes == row.swipes);
    let row = chat.rows.last().unwrap();
    assert_eq!((&*row.text, row.swipe, row.ending), ("Another way.", row.swipes - 1, Some(Ending::CutShort)));
    let written = |chat: &Chat| chat.messages.last().unwrap().text() == "Another way.";
    let stored = desk.stored_when(LAMP_ROOM, written).messages.pop().unwrap();
    assert_eq!(stored.swipes().len(), row.swipes);
    assert_eq!(stored.swipes()[..last.swipes().len()], *last.swipes());
    assert_eq!(stored.current().finish_reason(), Some("length"));
}

#[test]
fn the_same_again_and_more_of_it() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let old = desk.stored(LAMP_ROOM).messages.pop().unwrap();
    desk.window.act(write(Kind::Regenerate));
    let mut asked = desk.provider.asked();
    asked.say("Instead.");
    asked.end("stop");
    let chat = desk.window.until_chat(|chat| chat.live.is_none() && &*chat.rows.last().unwrap().text == "Instead.");
    let row = chat.rows.last().unwrap();
    assert!(*row.id != *old.id && row.swipes == 1 && row.name == old.name);

    desk.window.act(write(Kind::Continue));
    let mut asked = desk.provider.asked();
    let live = desk.window.until_chat(|chat| chat.live.is_some()).live.clone().unwrap();
    assert_eq!(&*live.row.as_ref().unwrap().text, "Instead.", "what is there already is still shown");
    asked.say("And then ");
    asked.say("some.");
    asked.end("stop");
    let whole = "Instead. And then some.";
    let chat = desk.window.until_chat(|chat| chat.live.is_none() && &*chat.rows.last().unwrap().text == whole);
    assert_eq!((&chat.rows.last().unwrap().id, chat.rows.last().unwrap().swipes), (&row.id, 1));
    desk.stored_when(LAMP_ROOM, |chat| chat.messages.last().unwrap().text() == whole);
}

#[test]
fn your_own_next_message_goes_into_the_composer() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let count = desk.stored(LAMP_ROOM).messages.len();
    desk.window.act(Act::Write { kind: Kind::Impersonate, steer: "In a hurry, {{user}}.".into() });
    let mut asked = desk.provider.asked();
    assert!(asked.body["messages"].to_string().contains("In a hurry, Wren."));
    let chat = desk.window.until_chat(|chat| chat.live.is_some());
    assert!(chat.live.as_ref().unwrap().row.is_none() && chat.rows.len() == count);
    asked.say(" I'm");
    // It can be read while it is written, as a reply can.
    desk.window.until_chat(|chat| chat.live.as_ref().is_some_and(|live| live.draft.as_deref() == Some(" I'm")));
    asked.say(" off.\n");
    asked.end("stop");
    let chat = desk.window.until_chat(|chat| chat.drafted.is_some());
    assert_eq!(&*chat.drafted.as_ref().unwrap().text, "I'm off.");
    assert_eq!((chat.rows.len(), desk.stored(LAMP_ROOM).messages.len()), (count, count));
    assert_eq!(desk.usage()[0]["feature"], "impersonate");
}

#[test]
fn what_cannot_be_said_yet_is_given_back() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    desk.window.act(say("Come in."));
    let _asked = desk.provider.asked();
    let count = desk.window.until_chat(|chat| chat.live.is_some()).rows.len();
    desk.window.act(say("And wipe your feet, {{char}}."));
    let chat = desk.window.until_chat(|chat| chat.drafted.is_some());
    assert_eq!(&*chat.drafted.as_ref().unwrap().text, "And wipe your feet, {{char}}.", "as it was typed");
    assert_eq!(chat.rows.len(), count);
}

#[test]
fn several_chats_at_once() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    desk.window.act(say("Tell me a story."));
    let mut lamp = desk.provider.asked();
    lamp.say("Once upon ");
    desk.window.chat(FERRY_LOG);
    desk.window.act(say("Any post?"));
    let mut ferry = desk.provider.asked();
    let state = |desk: &Desk, id: &str| desk.window.view.chats.iter().find(|line| line.chat.id == id).unwrap().state;
    desk.window.until(|view| view.chats.iter().filter(|line| line.state == State::Writing).count() == 2);

    // One goes on while the other is on screen, and says so when it is done.
    lamp.say("a time.");
    lamp.end("stop");
    desk.window.until(|view| view.chats.iter().any(|line| line.state == State::Unread));
    assert_eq!((state(&desk, LAMP_ROOM), state(&desk, FERRY_LOG)), (State::Unread, State::Writing));
    assert_eq!(&*desk.window.view.chat.as_ref().unwrap().chat, FERRY_LOG);
    desk.stored_when(LAMP_ROOM, |chat| chat.messages.last().unwrap().text() == "Once upon a time.");

    let chat = desk.window.chat(LAMP_ROOM);
    assert_eq!(&*chat.rows.last().unwrap().text, "Once upon a time.");
    desk.window.until(|view| view.chats.iter().all(|line| line.state != State::Unread));

    // Coming back to one that is still being written shows how far it is.
    ferry.say("Two letters");
    let chat = desk.window.chat(FERRY_LOG);
    assert!(chat.live.is_some());
    desk.window.until_chat(|chat| chat.live.as_ref().is_some_and(|live| live.words == 2));
    ferry.end("stop");
    desk.window.until_chat(|chat| chat.live.is_none());
    desk.window.until(|view| view.chats.iter().all(|line| line.state == State::Quiet));
}

#[test]
fn quitting_keeps_what_has_come() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    desk.window.act(say("Quick."));
    let mut asked = desk.provider.asked();
    asked.say("I was just about to");
    desk.window.until_chat(|chat| chat.live.as_ref().is_some_and(|live| live.words == 5));
    desk.window.engine.stop();
    let last = desk.stored(LAMP_ROOM).messages.pop().unwrap();
    assert!(last.text() == "I was just about to" && last.current().cut_short());
    desk.restart(LAMP_ROOM);
    let chat = desk.window.view.chat.clone().unwrap();
    assert_eq!((&*chat.rows.last().unwrap().text, chat.live.is_none()), ("I was just about to", true));
}

#[test]
fn a_reply_is_only_asked_for_when_there_can_be_one() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let count = desk.stored(LAMP_ROOM).messages.len();
    // Only macros: the variable is set, and nothing is said.
    desk.window.act(say(" {{setvar::hour::9}}{{setglobalvar::seen::yes}} "));
    desk.window.act(say(" \n "));
    desk.window.act(Act::Rename("Still here".into()));
    desk.window.until_chat(|chat| &*chat.title == "Still here");
    assert!(desk.provider.is_idle());
    desk.window.engine.stop();
    let stored = desk.stored(LAMP_ROOM);
    assert_eq!((stored.messages.len(), &stored.metadata["variables"]["hour"]), (count, &json!(9)));
    assert_eq!(desk.settings()["variables"], json!({ "seen": "yes" }));

    // Without a model the reason is there before anybody tries.
    let mut desk = Desk::new(LAMP_ROOM, &json!({ "models": {} }));
    let chat = desk.window.view.chat.clone().unwrap();
    assert_eq!(chat.blocked.as_deref(), Some("Choose a chat model to start writing."));
    desk.window.act(say("Hello?"));
    let chat = desk.window.until_chat(|chat| chat.trouble.is_some());
    assert_eq!(chat.trouble, chat.blocked);
    assert!(&*chat.rows.last().unwrap().text == "Hello?" && chat.live.is_none(), "what was said is kept");
}

#[test]
fn what_people_do_is_written_down() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let rows = Arc::clone(&desk.window.view.chat.as_ref().unwrap().rows);
    let (first, last) = (rows[1].id.clone(), rows.last().unwrap().id.clone());
    desk.window.act(Act::Edit { message: first.clone(), text: "Something else.".into() });
    desk.window.act(Act::Rethink { message: last.clone(), text: "Hm.".into() });
    desk.window.act(Act::Hide { from: 0, to: 1, hidden: true });
    desk.window.act(Act::Remove(rows[2].id.clone()));
    desk.window.act(Act::Rename("Renamed".into()));
    desk.window.act(Act::PlayAs(Some("sam".into())));
    desk.window.act(Act::Guides(wackchatter_story::snippets::Edit::Add { name: None, text: "Be brief.".into() }));
    desk.window.act(Act::Roll(wackchatter_story::dice::Formula::parse("1d1").unwrap()));
    let chat = desk.window.until_chat(|chat| chat.rows.last().is_some_and(|row| row.text.contains("1d1")));
    assert_eq!((&*chat.title, &*chat.persona.as_ref().unwrap().name), ("Renamed", "Sam"));
    assert_eq!((chat.guides.len(), &*chat.guides[0].name), (1, "Guide 1"));
    assert_eq!(chat.rows.last().unwrap().name, "Sam");

    desk.window.engine.stop();
    let stored = desk.stored(LAMP_ROOM);
    assert_eq!((&*stored.title, stored.messages.len()), ("Renamed", rows.len()));
    assert_eq!((stored.messages[1].text(), stored.messages[0].hidden), ("Something else.", true));
    assert!(!stored.messages.iter().any(|message| *message.id == *rows[2].id));
    let thought = stored.messages.iter().find(|message| *message.id == *last).unwrap();
    assert_eq!(thought.current().reasoning(), Some("Hm."));
    assert_eq!(
        (&stored.metadata["persona"], &stored.metadata["guides"][0]["text"]),
        (&json!("sam"), &json!("Be brief."))
    );
    assert_eq!(desk.settings()["personaId"], "sam");
}

#[test]
fn the_model_is_called_by_its_name() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let model = desk.window.view.desk.model.clone().unwrap();
    assert_eq!((&*model.name, model.connection.as_deref()), ("up", Some("Here")), "one nobody knows goes by its id");
    // Who you are came with the chat, and is written down a moment later.
    while desk.settings()["personaId"] != "wren" {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    change(
        &desk.root().join("settings.json"),
        &json!({ "models": { "chat": { "connectionId": "gone", "modelId": "anthropic/claude-opus-5.6" } } }),
    );
    desk.window.act(Act::Reload);
    let model = desk.window.until(|view| view.desk.model.as_ref().is_some_and(|model| &*model.name != "up"));
    let model = model.desk.model.as_ref().unwrap();
    assert_eq!((&*model.name, &model.connection), ("Claude Opus 5.6", &None));
}

#[test]
fn chats_come_and_go() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let count = desk.window.view.chats.len();
    let middle = desk.window.view.chat.as_ref().unwrap().rows[2].id.clone();
    desk.window.act(Act::Branch(middle));
    let branch = desk.window.until_chat(|chat| *chat.chat != *LAMP_ROOM);
    assert_eq!(branch.rows.len(), 3);
    desk.window.until(|view| view.chats.len() == count + 1);

    desk.window.engine.send(Command::NewChat("Mira Vale.png".into()));
    let new = desk.window.until_chat(|chat| *chat.chat != *branch.chat && *chat.chat != *LAMP_ROOM);
    assert_eq!((&*new.title, new.rows.len()), ("New chat", 1));
    assert!(new.rows[0].swipes > 1, "every greeting can be tried");
    assert_eq!(new.persona.as_ref().unwrap().name, "Wren", "you are who you were a moment ago");

    for id in [&new.chat, &branch.chat] {
        desk.window.engine.send(Command::DeleteChat(id.to_string()));
    }
    desk.window.until(|view| view.chats.len() == count && view.chat.is_none());
    assert_eq!(std::fs::read_dir(desk.root().join("backups")).unwrap().count(), 2);
}

#[test]
fn a_chat_that_cant_be_saved_says_so() {
    let mut desk = Desk::new(LAMP_ROOM, &json!({}));
    let mut theirs = desk.stored(LAMP_ROOM);
    let mut chats = wackchatter_library::Library::open(desk.root()).unwrap().chats().unwrap();
    theirs.title = "Theirs".into();
    chats.save(&mut theirs, &std::collections::HashSet::new(), 1).unwrap();

    desk.window.act(Act::Rename("Ours".into()));
    let chat = desk.window.until_chat(|chat| chat.unsaved.is_some());
    assert!(chat.unsaved.as_ref().unwrap().contains("Open it again"), "{:?}", chat.unsaved);
    assert_eq!(&*chat.title, "Ours", "nothing of it is lost while it is open");
    desk.window.act(Act::Reload);
    let chat = desk.window.until_chat(|chat| chat.unsaved.is_none());
    assert_eq!(&*chat.title, "Theirs");
}
