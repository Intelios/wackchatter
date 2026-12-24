//! Finding words in a chat.

use rune::Key;
use serde_json::json;
use wackchatter_library::sample::{LAMP_ROOM, LONG};

use super::replies::Real;

const FIELD: &str = "find in the chat";

impl Real {
    fn finds(&mut self, words: &str) {
        self.retype(FIELD, words);
        self.until(|app| app.view.finding.as_ref().is_some_and(|found| *found.words == *words));
        self.draw(90);
    }

    /// Where the mark is that somebody is at, if it is on screen.
    fn mark(&mut self) -> Option<f32> {
        self.window.find("found").map(|(_, y)| y).filter(|y| (90.0..1000.0).contains(y))
    }
}

#[test]
fn words_are_found_from_the_first_message_to_the_last() {
    let mut real = Real::sized(LONG, &json!({}), (1280.0, 1000.0));
    real.key(Key::Command('f'), true);
    real.draw(60);
    assert!(real.has_button("Done"));
    real.finds("soup");
    let many = real.window.state.view.finding.as_ref().unwrap().hits.len();
    assert!(many > 20, "only {many}");
    assert!(real.says(&format!(" of {many}")));
    assert!(real.mark().is_some(), "it is brought on screen");

    // Round and round: after the last comes the first, and before that the last.
    let place = |real: &Real| real.window.state.view.chat.as_ref().unwrap().rows.len();
    assert_eq!(place(&real), 600);
    for _ in 0..many {
        if real.says(&format!("{many} of {many}")) {
            break;
        }
        real.key(Key::Enter, false);
        real.draw(2);
    }
    real.draw(90);
    assert!(real.says(&format!("{many} of {many}")) && real.mark().is_some());
    real.click("Next");
    real.draw(120);
    assert!(real.says(&format!("1 of {many}")) && real.mark().is_some(), "at the other end of the chat");
    real.click("Previous");
    real.draw(120);
    assert!(real.says(&format!("{many} of {many}")) && real.mark().is_some());

    real.finds("no such words");
    assert!(real.says("Not found"));
    real.key(Key::Escape, false);
    real.draw(60);
    assert!(!real.has_button("Done") && real.has_button("Search everything"));
    real.until(|app| app.view.finding.is_none());
}

#[test]
fn what_was_found_stays_marked_while_the_chat_goes_on() {
    let mut real = Real::new(LAMP_ROOM);
    real.key(Key::Command('f'), true);
    real.draw(60);
    real.finds("LAMP");
    let many = |real: &Real| real.window.state.view.finding.as_ref().map_or(0, |found| found.hits.len());
    let before = many(&real);
    assert!(before > 1);
    real.send("Mind the lamp.");
    real.until(|app| app.view.finding.as_ref().is_some_and(|found| found.hits.len() == before + 1));
    real.draw(30);
    assert!(real.says(&format!(" of {}", before + 1)));

    // Another chat is another matter.
    let mut chat = |id: &str| {
        real.window.state.send(wackchatter_engine::Command::OpenChat(id.into()));
        real.until_chat(|chat| *chat.chat == *id);
        real.draw(60);
    };
    chat(LONG);
    assert!(!real.has_button("Done"));
}
