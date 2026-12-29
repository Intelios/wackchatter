//! The composer: what is typed, what comes of it, and what a model writes into it.

use rune::Key;
use serde_json::json;
use wackchatter_engine::{Act, Command, HiddenBy};
use wackchatter_library::sample::{FERRY_LOG, LAMP_ROOM};
use wackchatter_story::prompt::Role;
use wackchatter_story::snippets::Edit;

use super::FRAME;
use super::replies::Real;
use crate::margin::Tool;
use crate::popup::Popup;

impl Real {
    pub fn field(&self) -> String {
        format!("write {}", self.chat().chat)
    }

    /// Types into the composer, wherever the caret was before.
    pub fn write(&mut self, text: &str) {
        let field = self.field();
        self.window.click(&field);
        self.draw(2);
        self.type_in(text);
    }

    pub fn type_in(&mut self, text: &str) {
        for letter in text.chars() {
            self.key(Key::Text(letter.into()), false);
        }
    }

    pub fn written(&self) -> &str {
        self.window.state.line.shown()
    }

    /// Writes something and sends it.
    pub fn send(&mut self, text: &str) {
        self.write(text);
        self.key(Key::Enter, false);
    }

    pub fn has_button(&self, name: &str) -> bool {
        self.window.elements().iter().any(|one| one.role == "button" && one.label.as_deref() == Some(name))
    }

    pub fn click(&mut self, name: &str) {
        self.window.click_by_role("button", name);
        self.draw(2);
    }
}

#[test]
fn what_is_typed_is_sent_and_the_caret_comes_back_after_the_reply() {
    let mut real = Real::new(LAMP_ROOM);
    let count = real.chat().rows.len();
    // Half a turn up, it goes to the end.
    real.window.wheel_xy(800.0, 500.0, 0.0, 400.0);
    real.draw(20);
    real.send("  \"Who else has a key?\"");
    let mut asked = real.home.provider.asked();
    assert_eq!(asked.last("user"), "\"Who else has a key?\"");
    real.until_chat(|chat| chat.live.is_some() && chat.rows.len() == count + 1);
    assert_eq!(real.written(), "");
    real.draw(60);
    let last = real.chat().rows.last().unwrap().id.to_string();
    assert_eq!(real.window.scroll_at_bottom(&last), Some(true));

    // Nothing is typed while it writes, and the same button stops it.
    real.type_in("x");
    assert_eq!(real.written(), "");
    assert!(real.has_button("Stop") && !real.has_button("Send"));
    asked.say("Only the sea.");
    asked.end("stop");
    real.until_chat(|chat| chat.live.is_none());
    real.draw(2);
    real.type_in("Oh.");
    assert_eq!(real.written(), "Oh.");
}

#[test]
fn the_field_is_as_high_as_what_is_in_it() {
    let mut real = Real::new(LAMP_ROOM);
    let field = real.field();
    let height = |real: &Real| real.place(&field).expect("somewhere to write")[3];
    let line = height(&real);
    // A word without an end is broken where the line ends, and not cut off there.
    real.write(&format!("https://example.com/{}", "stairs".repeat(40)));
    real.draw(1);
    assert!(height(&real) > 2.0 * line - 20.0, "{} {line}", height(&real));
    // Sent, it is one line high at once, and the hint in it never takes more.
    real.key(Key::Enter, false);
    for _ in 0..4 {
        assert_eq!((real.written(), height(&real)), ("", line));
        real.draw(1);
    }
}

#[test]
fn why_something_did_not_work_takes_as_many_lines_as_it_needs() {
    let mut real = Real::new(LAMP_ROOM);
    real.send(&format!("/{}", "nope".repeat(60)));
    real.draw(30);
    let row = real.place("trouble").expect("why it didn't work");
    let elements = real.window.elements();
    let words = elements.iter().find(|one| one.text.as_ref().is_some_and(|text| text.contains("nopenope")));
    let words = words.expect("the words").rect;
    assert!(words[3] > 30.0 && words[0] + words[2] <= row[0] + row[2] + 0.5, "{row:?} {words:?}");
}

#[test]
fn a_reply_is_stopped_and_what_there_is_stays() {
    let mut real = Real::new(LAMP_ROOM);
    real.send("Go on.");
    let mut asked = real.home.provider.asked();
    asked.say("The lamp ");
    real.until_chat(|chat| chat.live.as_ref().is_some_and(|live| live.words == 2));
    real.window.click("send");
    real.until_chat(|chat| chat.live.is_none());
    assert_eq!(&*real.chat().rows.last().unwrap().text, "The lamp ");
}

#[test]
fn commands_are_done_and_a_wrong_one_says_why() {
    let mut real = Real::new(LAMP_ROOM);
    real.send("/nope");
    assert!(
        real.window.state.line.trouble().is_some_and(|why| why.contains("/nope")),
        "{:?}",
        real.window.state.line.trouble()
    );
    assert_eq!(real.written(), "/nope", "it can be put right");
    real.key(Key::Backspace, false);
    assert_eq!(real.window.state.line.trouble(), None);

    let clear = |real: &mut Real| {
        let field = real.field();
        real.window.click(&field);
        for _ in 0..real.written().len() {
            real.key(Key::Backspace, false);
        }
    };
    clear(&mut real);
    real.send("/hide 1-2");
    real.until_chat(|chat| chat.rows[1].hidden == Some(HiddenBy::Hand) && chat.rows[2].hidden.is_some());
    assert_eq!(real.written(), "");
    real.send("/rename The other lamp");
    real.until_chat(|chat| &*chat.title == "The other lamp");
    real.send("/persona nobody at all");
    assert_eq!(real.window.state.line.trouble(), Some("No persona matches \"nobody at all\"."));
    clear(&mut real);
    real.send("/persona none");
    real.until_chat(|chat| chat.persona.is_none());
    real.send("/roll 2d6");
    real.until_chat(|chat| chat.rows.last().is_some_and(|row| row.text.contains("2d6")));
}

#[test]
fn a_jump_shows_the_message_and_lights_it_up() {
    let mut real = Real::new(LAMP_ROOM);
    real.send("/jump 2");
    real.draw(5);
    let rect =
        |real: &Real| real.window.elements().iter().find(|one| one.path.ends_with("/lamp-2")).map(|one| one.rect);
    let [_, top, _, tall] = rect(&real).expect("it is drawn");
    assert!((top + tall / 2.0 - 480.0).abs() < 120.0, "{top} {tall}");
    assert_eq!(real.window.state.is_lit("lamp-2"), Some(true));
    real.draw(125);
    assert_eq!(real.window.state.is_lit("lamp-2"), Some(false));
    real.draw(80);
    assert_eq!(real.window.state.is_lit("lamp-2"), None);
    // The chat stays where somebody went.
    assert_eq!(rect(&real).map(|[_, top, _, _]| top), Some(top));
}

#[test]
fn a_model_writes_your_next_message_into_the_field() {
    let mut real = Real::new(LAMP_ROOM);
    real.write("He goes up.");
    real.click("Impersonate");
    let mut asked = real.home.provider.asked();
    assert!(asked.body["messages"].to_string().contains("He goes up."));
    real.until_chat(|chat| chat.live.is_some());
    assert_eq!(real.written(), "He goes up.", "until there is something else");
    asked.say("*He takes the");
    real.until(|app| app.line.shown() == "*He takes the");
    asked.say(" stairs.*\n");
    asked.end("stop");
    real.until_chat(|chat| chat.live.is_none());
    assert_eq!(real.written(), "*He takes the stairs.*");
    real.draw(2);
    // It can be changed at once, and what was there before is one step back.
    real.type_in("!");
    assert_eq!(real.written(), "*He takes the stairs.*!");
    real.key(Key::Command('z'), true);
    real.key(Key::Command('z'), true);
    assert_eq!(real.written(), "He goes up.");
}

#[test]
fn a_reply_is_guided_and_a_note_is_pinned() {
    let mut real = Real::new(LAMP_ROOM);
    let count = real.chat().rows.len();
    real.write("She drops the lamp.");
    real.click("Guide the next reply");
    let mut asked = real.home.provider.asked();
    assert!(asked.body["messages"].to_string().contains("She drops the lamp."));
    asked.say("It breaks.");
    asked.end("stop");
    real.until_chat(|chat| chat.live.is_none() && chat.rows.len() == count + 1);
    assert_eq!(real.written(), "She drops the lamp.", "it can be used again");

    real.click("Pin as a guide");
    real.until_chat(|chat| chat.guides.len() == 1);
    assert_eq!((real.written(), real.chat().guides[0].name.as_str()), ("", "She drops the lamp."));
    real.draw(3);

    // The name can be changed while the words stay, and it can be switched off and thrown away.
    real.click("Guides");
    assert_eq!(real.window.state.popup, Some(Popup::Guides));
    let id = real.chat().guides[0].id.clone();
    real.window.click(&format!("name of {id}"));
    real.draw(2);
    real.type_in("!");
    real.until_chat(|chat| chat.guides[0].name == "She drops the lamp.!");
    real.window.click_by_role("switch", "Enable She drops the lamp.!");
    real.until_chat(|chat| !chat.guides[0].on);
    real.click("Delete guide");
    assert_eq!(real.chat().guides.len(), 1, "that takes two presses");
    real.click("Click again to delete");
    real.until_chat(|chat| chat.guides.is_empty());
    real.draw(2);
    assert_eq!(real.window.state.popup, None);
}

#[test]
fn the_buttons_are_one_where_there_is_little_room() {
    let mut real = Real::sized(LAMP_ROOM, &json!({}), (1280.0, 860.0));
    let field = real.field();
    let room = |real: &Real| real.place(&field).expect("somewhere to write")[2];
    assert!(room(&real) > 500.0 && real.has_button("Impersonate"));
    real.open(Tool::Inspect);
    real.draw(2);
    assert!(room(&real) > 200.0 && !real.has_button("Impersonate"), "{}", room(&real));

    // All of them are in it, and what can't be done says why.
    real.write("She drops the lamp.");
    real.click("Other ways to write");
    assert_eq!(real.window.state.popup, Some(Popup::Acts));
    assert!(real.says("It goes by what you typed"));
    real.click("Guide the next reply");
    assert_eq!(real.window.state.popup, None);
    let mut asked = real.home.provider.asked();
    assert!(asked.body["messages"].to_string().contains("She drops the lamp."));
    real.until_chat(|chat| chat.live.is_some());
    real.click("Other ways to write");
    assert!(real.says("Wait for the current reply to finish."));
    real.click("Quick commands");
    assert_eq!(real.window.state.popup, Some(Popup::Commands));
    assert!(real.place("sheet").is_some_and(|[left, ..]| left >= 0.0));
    asked.say("It breaks.");
    asked.end("stop");
    real.until_chat(|chat| chat.live.is_none());
}

#[test]
fn how_guidance_goes_into_a_prompt_can_be_changed() {
    let mut real = Real::new(LAMP_ROOM);
    real.window.state.act(Act::Guides(Edit::Add { name: None, text: "Two paragraphs at most.".into() }));
    real.until_chat(|chat| chat.guides.len() == 1);
    real.click("Guides");
    real.click("Guidance settings");
    real.window.wheel_xy(680.0, 700.0, 0.0, -2000.0);
    real.draw(20);
    real.window.click("Guidance depth");
    // Letters aren't a depth, and up is one more.
    real.type_in("x");
    real.key(Key::Up, false);
    real.until(|app| app.view.desk.guidance.depth == 1);
    real.window.click_by_role("combobox", "Guidance role");
    real.draw(2);
    real.window.click_by_role("option", "Assistant");
    real.until(|app| app.view.desk.guidance.role == Role::Assistant);
    real.window.click("guidance template");
    real.type_in("!");
    real.until(|app| app.view.desk.guidance.template.contains('!'));

    // What nobody typed goes in with what is written.
    real.key(Key::Escape, false);
    assert_eq!(real.window.state.popup, None);
    real.write("The lamp goes out.");
    real.click("Guide the next reply");
    let asked = real.home.provider.asked();
    let messages = asked.body["messages"].as_array().unwrap();
    let steer = messages.iter().position(|one| one["content"].to_string().contains("The lamp goes out."));
    let steer = steer.expect("it is sent");
    assert_eq!(messages[steer]["role"], "assistant");
    // The guide goes in at the same depth, and one message comes after both.
    let after = |n: usize| messages[steer + n]["content"].to_string();
    assert!(after(1).contains("Two paragraphs") && after(2).contains("trying it out"));
}

#[test]
fn what_is_left_in_one_chat_waits_there() {
    let mut real = Real::new(LAMP_ROOM);
    real.write("Half a thou");
    real.window.state.send(Command::OpenChat(FERRY_LOG.into()));
    real.until_chat(|chat| *chat.chat == *FERRY_LOG);
    real.draw(3);
    assert_eq!(real.written(), "");
    real.write("Any post?");
    real.window.state.send(Command::OpenChat(LAMP_ROOM.into()));
    real.until_chat(|chat| *chat.chat == *LAMP_ROOM);
    real.draw(3);
    assert_eq!(real.written(), "Half a thou");
}

#[test]
fn names_are_finished_while_they_are_typed() {
    let mut real = Real::new(LAMP_ROOM);
    real.write("Good {{cha");
    let offers = |real: &Real| real.window.elements().iter().filter(|one| one.role == "option").count();
    assert!(offers(&real) > 0);
    real.key(Key::Enter, false);
    assert_eq!(real.written(), "Good {{char}}");
    assert_eq!(offers(&real), 0);
    for _ in 0..real.written().len() {
        real.key(Key::Backspace, false);
    }
    real.type_in("/un");
    assert_eq!(offers(&real), 1);
    // A press takes it too, and leaves the caret where it was.
    let option = real.window.elements().iter().find(|one| one.role == "option").map(|one| one.rect).unwrap();
    real.window.pointer_move(option[0] + 20.0, option[1] + 10.0);
    real.press_at(option[0] + 20.0, option[1] + 10.0);
    assert_eq!(real.written(), "/unhide ");
    real.type_in("1");
    assert_eq!(real.written(), "/unhide 1");
}

#[test]
fn a_quick_command_goes_under_what_is_written() {
    let commands = json!([{ "id": "1", "name": "An ending", "text": "Write an ending." }, { "id": "2", "name": "Blank", "text": " " }]);
    let mut real = Real::with(LAMP_ROOM, &json!({ "revealReplies": "live", "quickCommands": commands }));
    real.write("Now. ");
    real.click("Quick commands");
    assert!(!real.has_button("Blank"), "there is nothing in it to put anywhere");
    real.click("An ending");
    assert_eq!(real.written(), "Now.\nWrite an ending.");
    real.type_in("!");
    assert_eq!(real.written(), "Now.\nWrite an ending.!");

    real.click("Quick commands");
    real.window.click_by_role_in("sheet", "button", "Edit");
    real.draw(2);
    real.click("Add command");
    real.until(|app| app.view.desk.commands.len() == 3);
    assert_eq!(real.window.state.view.desk.commands[2].name, "Command 1");
    real.key(Key::Escape, false);
    assert_eq!(real.window.state.popup, None);
}

#[test]
fn a_window_at_rest_is_drawn_no_more_often_than_the_light_breathes() {
    let mut real = Real::new(LAMP_ROOM);
    real.window.window_focus(true);
    real.draw(120);
    // Whatever else wakes it doesn't leave it drawing more often than before.
    for _ in 0..5 {
        real.window.frame(0.013);
    }
    let (mut passed, mut frames) = (0.0, 0);
    while let Some(wait) = real.window.next_wake() {
        let wait = wait.as_secs_f64().max(FRAME);
        real.window.frame(wait);
        (passed, frames) = (passed + wait, frames + 1);
        if passed > 5.0 {
            break;
        }
    }
    assert!((40..=52).contains(&frames), "{frames}");
}
