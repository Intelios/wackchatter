//! What is marked where somebody writes, what is offered for it, and what the speller learns from that.

use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use wackchatter_library::sample::LAMP_ROOM;
use wackspell::Kind;

use super::FRAME;
use super::replies::Real;
use crate::app::App;
use crate::margin::Tool;

/// A chat, once the speller knows its library.
fn chat() -> Real {
    let mut real = Real::sized(LAMP_ROOM, &json!({ "revealReplies": "live" }), (1280.0, 860.0));
    real.until(|app| app.view.vocabulary.is_some());
    real
}

impl Real {
    pub fn marked(&self, field: &str) -> Vec<String> {
        self.window.state.spelling.seen(field).into_iter().map(|(word, _)| word).collect()
    }

    fn caret_point(&mut self, field: &str) -> [f32; 2] {
        self.draw(1);
        let [left, top, _, tall] = self.window.input_caret(field).expect("a caret");
        [left, top + tall / 2.0]
    }

    /// Right-clicks where the caret is, and says what the menu offers.
    pub fn secondary_at_caret(&mut self, field: &str) -> Vec<String> {
        let [x, y] = self.caret_point(field);
        self.secondary_at(x, y)
    }

    pub fn goes_left(&mut self, times: usize) {
        for _ in 0..times {
            self.key(Key::Left, false);
        }
    }

    /// What the library has of what the speller was told.
    fn learned(&self) -> Value {
        let file = std::fs::read_to_string(self.home.root().join("spelling.json"));
        file.map_or(Value::Null, |text| serde_json::from_str(&text).unwrap())
    }
}

#[test]
fn a_word_is_marked_once_somebody_is_through_with_it() {
    let mut real = chat();
    let field = real.field();
    real.write("I definately");
    assert!(real.marked(&field).is_empty(), "it isn't finished");
    real.type_in(" ");
    assert_eq!(real.marked(&field), ["definately"]);
    real.type_in("saw teh");
    real.draw(30);
    assert_eq!(real.marked(&field), ["definately"]);
    // After a second it doesn't seem to go on.
    real.draw(40);
    assert_eq!(real.marked(&field), ["definately", "teh"]);
    real.type_in(" cat. They lost there way.");
    let seen = real.window.state.spelling.seen(&field);
    assert_eq!(seen.last(), Some(&("there".to_owned(), Kind::WrongWord)));
    // It stays marked for whoever goes back into it.
    real.goes_left("way. ".len() + 2);
    assert_eq!(real.marked(&field), ["definately", "teh", "there"]);
}

#[test]
fn what_is_right_here_is_never_marked() {
    let mut real = chat();
    let field = real.field();
    real.write("{{user}} and orsolya ask {{chr}}, w-what about `teh = 1` https://exampel.com/teh. ");
    assert_eq!(real.marked(&field), [""; 0]);
}

#[test]
fn clicking_either_underline_offers_just_the_spelling_choices() {
    let mut real = chat();
    let field = real.field();
    real.write("I saw teh cat. They lost there way.");
    for (tail, action, guess, after) in [
        ("re way.", "Leave it", "their", "I saw teh cat. They lost their way."),
        ("h cat. They lost their", "Add to dictionary", "the", "I saw the cat. They lost their way."),
    ] {
        real.goes_left(tail.len());
        let [x, y] = real.caret_point(&field);
        real.key(Key::Right, false);
        real.press_at(x, y);
        let offers = real.offered();
        assert!(offers.iter().any(|item| item == action), "{offers:?}");
        assert!(!offers.iter().any(|item| item == "Paste"));
        real.picks(guess);
        assert_eq!(real.reads(&field), after);
    }
    real.key(Key::Command('z'), true);
    assert_eq!(real.reads(&field), "I saw teh cat. They lost their way.");
}

#[test]
fn typing_instead_of_picking_keeps_the_caret_where_the_click_put_it() {
    let mut real = chat();
    let field = real.field();
    real.write("I saw teh cat.");
    real.goes_left("h cat.".len());
    let [x, y] = real.caret_point(&field);
    real.goes_left(4);
    real.window.pointer_down(x, y);
    real.draw(2);
    assert!(!real.window.state.menu.is_open());
    real.window.pointer_up(x, y);
    real.draw(2);
    assert!(real.window.state.menu.is_open());
    real.type_in("s");
    assert!(!real.window.state.menu.is_open());
    assert_eq!(real.written(), "I saw tesh cat.");
}

#[test]
fn only_a_click_on_a_visible_mark_opens_suggestions() {
    let mut real = chat();
    let field = real.field();
    real.write("I saw teh");
    let [end, y] = real.caret_point(&field);
    real.press_at(end - 4.0, y);
    assert!(!real.window.state.menu.is_open(), "the word is still being typed");
    real.draw(80);
    assert_eq!(real.marked(&field), ["teh"]);
    real.press_at(end + 4.0, y);
    assert!(!real.window.state.menu.is_open(), "blank space after the word");
    real.window.pointer_down(end - 4.0, y);
    real.draw(2);
    real.window.pointer_move(end - 45.0, y);
    real.draw(2);
    real.window.pointer_up(end - 45.0, y);
    real.draw(2);
    assert!(!real.window.state.menu.is_open(), "dragging still selects text");
    real.type_in("!");
    assert!(!real.written().contains("teh"));
}

#[test]
fn a_word_is_put_right_from_the_menu() {
    let mut real = chat();
    let field = real.field();
    real.write("I definately saw it");
    real.goes_left("tely saw it".len());
    let offers = real.secondary_at_caret(&field);
    // Down here all of it is turned round, so that the best is at the pointer.
    assert_eq!(offers[..4], ["Cut", "Copy", "Paste", "Add to dictionary"]);
    assert_eq!(offers.last().map(String::as_str), Some("definitely"));
    real.picks("definitely");
    assert_eq!(real.reads(&field), "I definitely saw it");
    assert_eq!(real.marked(&field), [""; 0]);
    real.type_in("!");
    assert_eq!(real.reads(&field), "I definitely! saw it", "the caret is behind it");
    // It is one step back to what somebody typed.
    real.key(Key::Command('z'), true);
    real.key(Key::Command('z'), true);
    assert_eq!(real.reads(&field), "I definately saw it");
    real.until(|app| app.view.vocabulary.as_ref().unwrap().learned == 1);
    assert_eq!(real.learned(), json!({ "fixes": [{ "typed": "definately", "meant": "definitely", "times": 1 }] }));
}

#[test]
fn a_right_click_beside_a_word_leaves_it_alone() {
    let mut real = chat();
    let clipboard = rune::clipboard::memory();
    real.window.use_clipboard(&clipboard);
    let field = real.field();
    real.write("so");
    real.key(Key::Command('a'), true);
    real.key(Key::Command('c'), true);
    real.retype(&field, "I saw teh");
    real.draw(80);
    // The caret is at its end, where somebody may only want to paste something.
    let offers = real.secondary_at_caret(&field);
    assert!(offers.contains(&"the".to_owned()), "{offers:?} for {:?} in {:?}", real.marked(&field), real.reads(&field));
    real.picks("Paste");
    assert_eq!(real.reads(&field), "I saw tehso");
}

#[test]
fn a_word_of_theirs_is_added_and_taken_out_again() {
    let mut real = chat();
    let field = real.field();
    real.write("a smol cat ");
    assert_eq!(real.marked(&field), ["smol"]);
    real.goes_left("ol cat ".len());
    real.secondary_at_caret(&field);
    real.picks("Add to dictionary");
    let is_known = |app: &App, words: usize| app.view.vocabulary.as_ref().unwrap().words.len() == words;
    real.until(|app| is_known(app, 1));
    real.draw(1);
    assert_eq!(real.marked(&field), [""; 0]);
    assert_eq!(real.reads(&field), "a smol cat ");

    real.open(Tool::Settings);
    real.window.click_by_role("tab", "Text");
    real.draw(60);
    assert!(real.says("Your words"));
    real.click("Take smol out");
    real.until(|app| is_known(app, 0));
    real.draw(1);
    assert_eq!(real.marked(&field), ["smol"]);
    assert_eq!(real.learned(), json!({ "words": [] }));
}

#[test]
fn a_word_that_is_right_where_it_stands_is_left() {
    let mut real = chat();
    let field = real.field();
    real.write("They lost there way. ");
    assert_eq!(real.marked(&field), ["there"]);
    real.goes_left("re way. ".len());
    let offers = real.secondary_at_caret(&field);
    assert!(offers.contains(&"their".to_owned()) && !offers.contains(&"Add to dictionary".to_owned()), "{offers:?}");
    real.picks("Leave it");
    real.until(|app| app.view.vocabulary.as_ref().unwrap().learned == 1);
    real.draw(1);
    assert_eq!(real.marked(&field), [""; 0]);
    assert_eq!(real.learned(), json!({ "left": [["lost", "there", "way"]] }));

    // What was learned goes with a second press, and not before.
    real.open(Tool::Settings);
    real.window.click_by_role("tab", "Text");
    real.draw(60);
    real.click("Forget it");
    assert_eq!(real.window.state.view.vocabulary.as_ref().unwrap().learned, 1);
    real.click("Click again to forget");
    real.until(|app| app.view.vocabulary.as_ref().unwrap().learned == 0);
    real.draw(1);
    assert_eq!(real.marked(&field), ["there"]);
}

#[test]
fn what_somebody_puts_right_themselves_is_learned() {
    let mut real = chat();
    let field = real.field();
    real.write("see teh ");
    assert_eq!(real.marked(&field), ["teh"]);
    for _ in 0..3 {
        real.key(Key::Backspace, false);
    }
    real.type_in("he cat");
    assert_eq!(real.reads(&field), "see the cat");
    real.until(|app| app.view.vocabulary.as_ref().unwrap().learned == 1);
    assert_eq!(real.learned(), json!({ "fixes": [{ "typed": "teh", "meant": "the", "times": 1 }] }));
}

#[test]
fn nothing_is_marked_while_nobody_wants_it() {
    let mut real = Real::sized(LAMP_ROOM, &json!({ "revealReplies": "live", "spellcheck": false }), (1280.0, 860.0));
    let field = real.field();
    real.write("teh cat ");
    real.draw(60);
    assert_eq!(real.marked(&field), [""; 0]);
    real.goes_left("h cat ".len());
    assert_eq!(real.secondary_at_caret(&field), ["Cut", "Copy", "Paste"]);
    real.key(Key::Escape, false);
    real.open(Tool::Settings);
    real.window.click_by_role("tab", "Text");
    real.draw(60);
    real.window.click_by_role("switch", "Mark misspelled words");
    real.until(|app| app.view.vocabulary.is_some());
    real.draw(1);
    assert_eq!(real.marked(&field), ["teh"]);
}

/// Everywhere that somebody writes sentences: a scene that shows it, a button that opens it there if it takes one, and
/// how the name of the field begins.
const FIELDS: [(&str, &str, &str); 23] = [
    ("line", "", "write "),
    ("editing", "", "edit words "),
    ("unfolded", "Edit reasoning", "edit thoughts "),
    ("studio, definition", "", "studio Text(\"description\")"),
    ("studio, greetings", "", "studio "),
    ("memory", "Edit ", "memory text"),
    ("prompt", "", "prompt text"),
    ("preset", "Impersonate", "impersonation_prompt"),
    ("co-creator", "", "what you want"),
    ("co-creator", "", "field "),
    ("co-creator", "Say it another way", "put it another way"),
    ("co-creator, side chat", "", "ask on the side"),
    ("co-creator, bench", "", "say on the bench"),
    ("co-creator, giving", "", "what about it"),
    ("persona", "", "persona description"),
    ("persona drafted", "", "draft description"),
    ("quick command editor", "", "text of "),
    ("guidance", "", "guidance template"),
    ("lore entry", "", "entry text"),
    ("arena, labelled", "", "the cue they all answer"),
    ("arena, setup", "", "new cue"),
    ("arena, setup", "", "cue "),
    ("arena, new tournament", "", "cue of stage "),
];

fn presses(window: &mut Runtime<App>, key: Key, cmd: bool) {
    window.key(KeyEvent { key, mods: Mods { cmd, ..Mods::default() } });
    window.frame(FRAME);
}

fn press(window: &mut Runtime<App>, [left, top, wide, tall]: [f32; 4]) {
    window.pointer_down(left + wide / 2.0, top + tall / 2.0);
    window.pointer_up(left + wide / 2.0, top + tall / 2.0);
    window.frame(FRAME);
    window.frame(FRAME);
}

/// Types a word that is misspelled at the end of a field and puts it right, with the mouse alone.
fn puts_right(scene: &str, opens: &str, field: &str, secondary: bool) -> Result<(), String> {
    // All of it is in view, and nobody has to scroll.
    let mut window = super::window(scene, (1680.0, 6000.0));
    if !opens.is_empty() {
        let is_it = |words: &Option<String>| words.as_ref().is_some_and(|words| words.starts_with(opens));
        let one = window.elements().into_iter().find(|one| is_it(&one.label) || is_it(&one.text));
        press(&mut window, one.ok_or("nothing opens it")?.rect);
        (0..30).for_each(|_| _ = window.frame(FRAME));
    }
    let mut fields = window.state.spelling.fields();
    fields.sort();
    let Some(key) = fields.iter().find(|key| key.starts_with(field)).cloned() else {
        return Err(format!("there are only {fields:?}"));
    };
    window.click(&key);
    window.frame(FRAME);
    presses(&mut window, Key::Down, true);
    for letter in " teh ".chars() {
        presses(&mut window, Key::Text(letter.into()), false);
    }
    let seen = window.state.spelling.seen(&key);
    if seen.last() != Some(&("teh".to_owned(), Kind::Misspelled)) {
        return Err(format!("{seen:?} is marked"));
    }
    presses(&mut window, Key::Left, false);
    presses(&mut window, Key::Left, false);
    let [left, top, _, tall] = window.input_caret(&key).ok_or("the caret isn't there")?;
    if secondary {
        window.secondary_down(left, top + tall / 2.0);
        window.secondary_up(left, top + tall / 2.0);
        window.frame(FRAME);
    } else {
        press(&mut window, [left, top, 0.0, tall]);
    }
    let offer = window.elements().into_iter().find(|one| one.role == "menuitem" && one.label.as_deref() == Some("the"));
    press(&mut window, offer.ok_or("it isn't offered")?.rect);
    let seen = window.state.spelling.seen(&key);
    let reads = window.elements().iter().filter_map(|one| one.text.clone()).any(|text| text.contains(" the "));
    if !reads || seen.iter().any(|(word, _)| word == "teh") {
        return Err(format!("it wasn't put in, and {seen:?} is marked"));
    }
    Ok(())
}

#[test]
fn every_field_is_looked_after() {
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let tries = FIELDS.map(|(scene, opens, field)| {
            let both = move || {
                puts_right(scene, opens, field, false).map_err(|why| format!("click: {why}"))?;
                puts_right(scene, opens, field, true).map_err(|why| format!("right click: {why}"))
            };
            (scene, field, scope.spawn(both))
        });
        let tries = tries.into_iter().map(|(scene, field, tries)| (scene, field, tries.join()));
        tries
            .filter_map(|(scene, field, tried)| match tried {
                Ok(Ok(())) => None,
                Ok(Err(why)) => Some(format!("in {scene}, {field}: {why}")),
                Err(_) => Some(format!("in {scene}, {field}: it fell over")),
            })
            .collect()
    });
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
