//! The settings: their chapters, and working on text.

use rune::Key;
use serde_json::json;
use wackchatter_engine::Rules;
use wackchatter_library::sample::LAMP_ROOM;
use wackchatter_story::regex::Script;

use super::replies::Real;
use crate::margin::Tool;

const FIND: &str = "script pattern";

impl Real {
    /// The settings at a chapter, beside a chat.
    pub fn chapter(name: &str) -> Self {
        let mut real = Self::sized(LAMP_ROOM, &json!({ "revealReplies": "live" }), (1680.0, 1900.0));
        real.open(Tool::Settings);
        real.window.click_by_role("tab", name);
        real.draw(60);
        real
    }

    #[track_caller]
    fn until_rules(&mut self, ready: impl Fn(&Rules) -> bool) {
        self.until(|app| ready(&app.view.rules));
        self.draw(60);
    }

    fn scripts(&self) -> Vec<&str> {
        self.window.state.view.rules.scripts.iter().map(|script| &*script.script_name).collect()
    }
}

#[test]
fn a_script_is_written_and_tried_where_it_is_listed() {
    let mut real = Real::chapter("Text");
    assert!(real.says("2 of 2 on") && real.says("What happens to text on its way in and out."));

    // A new one opens itself, and its name is there to be typed over.
    real.click("Add script");
    real.until_rules(|rules| rules.scripts.len() == 3);
    assert_eq!((&*real.reads("script name"), real.window.state.view.rules.broken.len()), ("Script 1", 0));
    real.type_in("No lamps");
    real.until_rules(|rules| rules.scripts[2].script_name == "No lamps");

    real.retype("script sample", "The lamp is lit.");
    real.draw(30);
    assert!(real.says("Enter a pattern above."));
    real.retype(FIND, "/lamp(/g");
    real.until_rules(|rules| !rules.broken.is_empty());
    assert!(real.says("This pattern does not compile."));
    real.retype(FIND, "/lamp/g");
    real.until_rules(|rules| rules.broken.is_empty());
    real.retype("script replacement", "candle");
    real.until_rules(|rules| rules.tried.as_ref().is_some_and(|tried| tried.came.is_some()));
    assert!(real.says("The candle is lit."));
    let told =
        |real: &Real| real.window.state.view.chat.as_ref().unwrap().rows.iter().any(|row| row.text.contains("candle"));
    assert!(told(&real), "it works in the chat beside it");

    // Whom it is for, how far back, and what of it a model gets to see.
    real.window.click_by_role("switch", "Your messages");
    real.until_rules(|rules| rules.scripts[2].placement == [2]);
    real.window.click_by_role("switch", "Replies");
    real.until_rules(|rules| rules.scripts[2].placement.is_empty());
    assert!(real.says("Nothing selected, so this script never runs.") && !told(&real));
    real.retype("from depth", "2");
    real.until_rules(|rules| rules.scripts[2].min_depth == Some(2));
    real.retype("from depth", "");
    real.until_rules(|rules| rules.scripts[2].min_depth.is_none());
    real.choose("Affects", "Both — display and prompt");
    real.until_rules(|rules| rules.scripts[2].prompt_only && rules.scripts[2].markdown_only);

    // Their order counts, so it can be changed.
    real.click("Move No lamps up");
    real.until_rules(|rules| rules.scripts[1].script_name == "No lamps");
    real.click("Duplicate");
    real.until_rules(|rules| rules.scripts.len() == 4);
    assert_eq!(real.scripts(), ["Hide status tags", "No lamps", "No lamps copy", "Hide speaker tags"]);
    real.window.click("delete the script");
    real.draw(10);
    assert_eq!(real.scripts().len(), 4, "it takes another press");
    real.window.click("delete the script");
    real.until_rules(|rules| rules.scripts.len() == 3);

    real.window.click_by_role("switch", "No lamps copy enabled");
    let off = |script: &Script| script.script_name == "No lamps copy" && script.disabled;
    real.until_rules(|rules| rules.scripts.iter().any(off));
    assert!(real.says("2 of 3 on"));
}

#[test]
fn tags_are_hidden_and_shown_again() {
    let mut real = Real::chapter("Text");
    let hidden = |real: &mut Real, tags: &'static [&str]| {
        real.until(|app| app.view.desk.hidden_tags.iter().map(|tag| &**tag).eq(tags.iter().copied()));
        real.draw(30);
    };
    let field = "add a hidden tag";
    real.retype(field, " slow burn ");
    real.key(Key::Enter, false);
    hidden(&mut real, &["slow burn"]);
    assert_eq!(real.reads(field), "", "there is room for the next one");
    real.type_in("slow burn");
    real.key(Key::Enter, false);
    real.type_in("sea");
    real.key(Key::Enter, false);
    hidden(&mut real, &["slow burn", "sea"]);
    real.click("Stop hiding slow burn");
    hidden(&mut real, &["sea"]);
}

#[test]
fn the_search_goes_to_a_setting() {
    let mut real = Real::sized(LAMP_ROOM, &json!({}), (1280.0, 860.0));
    real.click("Search everything");
    real.draw(30);
    real.type_in("find replace");
    real.draw(30);
    assert!(real.says("Settings · Text"));
    real.key(Key::Enter, false);
    real.draw(60);
    assert_eq!(real.tool(), Some(Tool::Settings));
    assert!(real.says("REGEX SCRIPTS") && !real.says("New connection"));
}

#[test]
fn the_look_changes_behind_the_chat_at_once() {
    let mut real = Real::chapter("Look");
    let chosen = |app: &crate::app::App| app.view.gallery.chosen.as_deref().map(str::to_owned);
    real.window.click_by_role("button", "Stargazer");
    real.until(|app| chosen(app).as_deref() == Some("builtin:stargazer"));
    real.draw(60);
    assert!(real.says("paired with Stargazer"));

    // Snow belongs to the picture it was picked for.
    real.window.click_by_role("button", "Snow");
    real.until(|app| app.view.background.effect == Some(wackchatter_engine::Effect::Snow));
    real.draw(30);
    real.window.click_by_role("radio", "In front");
    real.until(|app| app.view.background.in_front);
    real.draw(30);
    real.window.click_by_role("switch", "Animated effects");
    real.until(|app| app.view.background.effect.is_none());

    // While a slider is held, only that one is left of the margin. A key only changes it.
    let before = real.window.state.view.background.dim;
    real.window.focus_by_role("slider", "Dim");
    real.key(Key::Right, false);
    real.until(|app| app.view.background.dim > before);
    assert!(!real.window.state.is_held());
    let [x, y, w, h] = real.place("Dim").expect("a slider");
    real.window.pointer_move(x + w / 2.0, y + h / 2.0);
    real.window.pointer_down(x + w / 2.0, y + h / 2.0);
    real.window.pointer_move(x + w / 2.0 + 30.0, y + h / 2.0);
    real.draw(5);
    assert!(real.window.state.is_held());
    real.window.pointer_up(x + w / 2.0 + 30.0, y + h / 2.0);
    real.draw(30);
    assert!(!real.window.state.is_held());

    real.window.click_by_role("switch", "Colour quoted dialogue");
    real.until(|app| !app.view.desk.coloured);
    real.window.click_by_role("button", "No background");
    real.until(|app| app.view.background.picture.is_none());
}
