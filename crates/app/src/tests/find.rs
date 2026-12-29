//! Finding words, in a chat and on every other page.

use rune::Key;
use serde_json::json;
use wackchatter_library::sample::{CAUSEWAY, LAMP_ROOM, LONG};
use wackchatter_story::card::work::Section;

use super::cocreators::MIRA;
use super::replies::Real;
use super::studio::ARCHIVIST;
use crate::find::Area;
use crate::margin::Tool;

const FIELD: &str = "find on the page";

impl Real {
    /// Opens the field with ⌘F and looks for this anywhere but in a chat. Returns how many there are.
    #[track_caller]
    fn looks_for(&mut self, words: &str) -> usize {
        self.key(Key::Command('f'), true);
        self.draw(60);
        assert!(self.has_button("Done"), "there is a field for it");
        self.retype(FIELD, words);
        self.draw(60);
        self.window.state.island.find.looks.borrow().so_far().expect("it was looked for").1
    }

    /// Goes through all of them, one after another, and has each be on screen.
    #[track_caller]
    fn goes_through(&mut self, many: usize) {
        for n in 1..=many {
            assert!(self.says(&format!("{n} of {many}")), "it is at {n} of {many}");
            self.until(|_| true);
            assert!(self.comes().is_some(), "{n} of {many} is brought on screen");
            self.key(Key::Enter, false);
            self.draw(1);
        }
        self.draw(90);
        assert!(self.says(&format!("1 of {many}")), "after the last comes the first");
    }

    /// Where the mark is that somebody is at, once what it is in was opened.
    fn comes(&mut self) -> Option<f32> {
        let start = std::time::Instant::now();
        while start.elapsed().as_secs() < 3 {
            self.draw(60);
            let tall = self.window.elements().first().map_or(900.0, |all| all.rect[3]);
            if let Some(y) = self.window.find("found").map(|(_, y)| y).filter(|y| (70.0..tall).contains(y)) {
                return Some(y);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        None
    }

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

#[test]
fn all_of_a_card_is_looked_through_in_the_studio() {
    let mut real = Real::crafting(Some(ARCHIVIST));
    // Once in the description, in the last greeting, in what is said about it, and in an entry of its lorebook: its
    // name, both of its keys and what it says.
    let many = real.looks_for("drawer");
    assert_eq!(many, 7);
    real.goes_through(many);
    real.key(Key::Enter, false);
    assert!(real.comes().is_some());
    assert!(real.says("2 of 7") && real.window.state.studio.shown_section() == Section::Greetings);

    // Whoever is done is where the words are, and can go on writing there.
    real.key(Key::Escape, false);
    real.draw(30);
    assert!(!real.has_button("Done"));
    real.type_in("box");
    real.until(crate::app::App::follows_card);
    let says = real.window.state.studio.greeting_says(0).to_owned();
    assert!(says.contains("pulls the box all the way out"), "{says}");

    // The next time it is there for another word, and takes nobody anywhere for the last one.
    real.does(|app, _| app.show_section(Section::Prompts));
    real.key(Key::Command('f'), true);
    real.draw(60);
    assert!(real.says("1 of 6") && real.window.state.studio.shown_section() == Section::Prompts);
    real.key(Key::Enter, false);
    assert!(real.comes().is_some() && real.says("1 of 6"));
    assert_eq!(real.window.state.studio.shown_section(), Section::Definition);
    assert_eq!(real.looks_for("drawer"), 6);
    assert_eq!(real.looks_for("nothing of the kind"), 0);
    assert!(real.says("Not found"));
}

#[test]
fn the_page_is_looked_through_while_somebody_writes_on_it() {
    let mut real = Real::crafting(Some(ARCHIVIST));
    real.does(|app, _| app.show_section(Section::Definition));
    real.draw(30);
    assert_eq!(real.looks_for("grey"), 3);
    let field = "studio Text(\"personality\")";
    real.retype(field, "Grey, through and through.");
    real.until(crate::app::App::follows_card);
    real.draw(30);
    assert!(real.says("1 of 4"), "nobody is taken anywhere for that");
    // From wherever somebody is, the next one is a key away.
    real.key(Key::Command('g'), true);
    assert!(real.comes().is_some() && real.says("2 of 4"));
}

#[test]
fn a_co_creator_finds_words_in_the_card_and_in_what_was_said() {
    let mut real = Real::about(Some(MIRA));
    real.writes("Tell me about the gate.");
    let mut asked = real.home.provider.asked();
    asked.say("The *gate* sticks, and the **gate** squeaks.");
    asked.end("stop");
    real.until(|app| app.session().is_some_and(|session| session.live.is_none() && session.talk.len() == 2));
    real.draw(30);

    let many = real.looks_for("light");
    assert_eq!(real.window.state.island.find.area, Area::Draft);
    assert!(many > 4, "in the description, the scenario, a tag and the notes: {many}");
    real.goes_through(many);

    // The conversation is a press away, and begins with what was said last. It is marked as it reads.
    real.retype(FIELD, "gate");
    real.window.click_by_role("radio", "Conversation");
    real.draw(60);
    assert!(real.says("3 of 3"));
    assert!(real.comes().is_some());
    real.click("Previous");
    real.click("Previous");
    assert!(real.says("1 of 3") && real.comes().is_some());
    real.key(Key::Escape, false);
    real.draw(30);
    assert!(!real.has_button("Done"));
}

#[test]
fn a_long_text_unfolds_and_what_stood_there_before_is_looked_through_too() {
    let mut real = Real::about(Some(MIRA));
    real.writes("Tell me everything.");
    let long = "She trims the wick, and says nothing about the sea. ".repeat(60) + "Then there is the ledger.";
    real.answers("write_field", &json!({ "field": "description", "text": long }), "Done.");
    // Nothing of it is new any more, so it is folded.
    real.writes("Thank you.");
    let mut asked = real.home.provider.asked();
    asked.say("There you are.");
    asked.end("stop");
    real.until(|app| app.session().is_some_and(|session| session.live.is_none() && session.marks.is_empty()));
    real.draw(30);
    assert!(real.has_button("Read it all"));
    assert_eq!(real.looks_for("ledger"), 1);
    assert!(real.comes().is_some() && !real.has_button("Read it all"));
    real.key(Key::Escape, false);
    real.draw(30);

    // A text can show what stood there before, struck through.
    real.writes("Put the lamp out.");
    real.answers("write_field", &json!({ "field": "scenario", "text": "The lamp is out." }), "Done.");
    assert_eq!(real.looks_for("lighthouse"), 1, "only the tag");
    real.does(|app, _| app.cocreator.show_before("scenario"));
    real.draw(30);
    assert!(real.says(" of 2"));
    real.click("Next");
    assert!(real.comes().is_some());
}

#[test]
fn a_prompt_that_is_not_open_is_found_and_opened() {
    let settings = json!({ "presetId": wackchatter_library::sample::LONG_EVENINGS });
    let mut real = Real::sized(LAMP_ROOM, &settings, (1680.0, 1000.0));
    real.open(Tool::Preset);
    real.until(|app| app.view.bench.weight.is_some());
    real.draw(60);
    // With the pointer over the chat it is the chat, and over the preset the preset.
    real.window.pointer_move(300.0, 500.0);
    real.key(Key::Command('f'), true);
    real.draw(30);
    assert_eq!(real.window.state.island.find.area, Area::Chat);
    real.click("Done");
    real.window.pointer_move(1400.0, 600.0);
    real.draw(2);
    let many = real.looks_for("worn-out");
    assert_eq!(real.window.state.island.find.area, Area::Tool(Tool::Preset));
    assert!(many > 0);
    real.goes_through(many);
    // Escape in the field only puts that away.
    real.key(Key::Escape, false);
    real.draw(30);
    assert!(real.window.state.margin.tool == Some(Tool::Preset) && !real.has_button("Done"));

    // The chat is a press away.
    real.key(Key::Command('g'), true);
    real.draw(30);
    real.window.click_by_role("radio", "Chat");
    real.until(|app| app.view.finding.is_some());
    real.window.click_by_role("radio", "Preset");
    real.until(|app| app.view.finding.is_none());
    // And what is looked through goes away with the tool.
    real.open(None);
    real.draw(60);
    assert!(!real.has_button("Done"));
}

#[test]
fn an_entry_that_is_not_open_is_found_and_opened() {
    let mut real = Real::in_the_book();
    real.window.pointer_move(300.0, 700.0);
    real.draw(2);
    let entries = real.window.state.view.books.open.as_ref().unwrap().entries.clone();
    let says: usize = entries.iter().map(|entry| entry.text("content").matches("the ").count()).sum();
    let many = real.looks_for("the ");
    assert_eq!(real.window.state.island.find.area, Area::Tool(Tool::Lorebooks));
    assert!(says > 0 && many >= says, "{many} of {says} in {CAUSEWAY}");
    real.goes_through(many);
}

#[test]
fn what_was_sent_is_looked_through_to_the_last_message() {
    let mut real = Real::inspecting();
    real.send("Mind the thirteenth step.");
    let mut asked = real.home.provider.asked();
    asked.say("There.");
    asked.end("stop");
    real.until(|app| app.view.inspection.as_ref().is_some_and(|one| one.sheet.is_some()));
    real.until_chat(|chat| chat.live.is_none());
    real.draw(60);
    real.window.pointer_move(1300.0, 700.0);
    real.draw(2);
    let many = real.looks_for("soup");
    assert!(many > 20, "in the history as well: {many}");
    for n in 1..=3 {
        assert!(real.says(&format!("{n} of ")) && real.comes().is_some(), "{n}");
        real.key(Key::Enter, false);
    }
    real.key(Key::Command('g'), true);
    (0..5).for_each(|_| real.click("Previous"));
    assert!(real.comes().is_some() && real.says(&format!("{many} of {many}")), "the last is before the first");
    real.does(|app, _| app.inspect.show_raw(true));
    real.draw(2);
    real.click("Next");
    real.draw(60);
    assert!(real.comes().is_some(), "and in the request as it went off");
}

#[test]
fn any_other_page_is_looked_through_as_it_is() {
    let mut real = Real::new(LAMP_ROOM);
    real.open(Tool::Settings);
    real.draw(60);
    let [left, top, wide, tall] = real.place("margin").unwrap();
    real.window.pointer_move(left + wide / 2.0, top + tall / 2.0);
    real.draw(2);
    let many = real.looks_for("con");
    assert_eq!(real.window.state.island.find.area, Area::Tool(Tool::Settings));
    assert!(many > 1);
    real.goes_through(many);
}

#[test]
fn what_is_open_over_the_page_is_looked_through_by_itself() {
    let mut real = Real::about(Some(MIRA));
    real.click("Instructions");
    real.draw(30);
    real.type_in("Mind the gate. Never a gate without a lamp.");
    assert_eq!(real.looks_for("gate"), 2, "nothing of the card behind it");
    real.goes_through(2);
    real.key(Key::Escape, false);
    real.draw(30);
    assert!(!real.has_button("Done") && real.has_button("Apply"), "only the search is gone");
    real.key(Key::Escape, false);
    real.draw(30);
    assert!(!real.has_button("Apply"));
}

#[test]
fn a_page_with_a_search_of_its_own_goes_there() {
    let mut real = Real::new(LAMP_ROOM);
    real.open(Tool::Characters);
    real.draw(60);
    real.window.pointer_move(200.0, 600.0);
    real.draw(2);
    real.key(Key::Command('f'), true);
    real.draw(30);
    assert!(!real.has_button("Done"));
    real.type_in("orso");
    real.draw(5);
    assert_eq!(real.reads("search characters"), "orso");

    let mut real = Real::crafting(None);
    real.key(Key::Command('f'), true);
    real.draw(30);
    real.type_in("mira");
    assert_eq!(real.reads("search cards"), "mira");
    // At home there is nothing to look through but everything.
    real.does(|app, tx| app.go_home(tx));
    real.until(|app| app.is_home());
    real.draw(30);
    real.key(Key::Command('f'), true);
    real.draw(30);
    real.type_in("lamp");
    assert_eq!(real.reads("search"), "lamp");
}
