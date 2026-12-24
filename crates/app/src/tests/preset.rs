//! The preset: changed where it counts at once, and kept when somebody says so.

use rune::Key;
use serde_json::{Value, json};
use wackchatter_library::Library;
use wackchatter_library::sample::{LAMP_ROOM, LONG_EVENINGS};
use wackchatter_story::draft::{Draft, Prompt};
use wackchatter_story::js;

use super::replies::Real;
use crate::margin::Tool;

/// The third and the fourth prompt of the made-up preset.
const PACING: &str = "custom-00000000-0000-4000-8000-000000000001";
const SLOW_BURN: &str = "custom-00000000-0000-4000-8000-000000000002";

impl Real {
    /// A chat with its preset beside it, in a window that shows all of it.
    fn tuning() -> Self {
        let settings = json!({ "revealReplies": "live", "presetId": LONG_EVENINGS });
        let mut real = Self::sized(LAMP_ROOM, &settings, (1680.0, 2400.0));
        real.open(Tool::Preset);
        real.until(|app| app.view.bench.weight.as_ref().is_some_and(|weight| weight.chat));
        real.draw(60);
        real
    }

    /// Goes on until this many things aren't saved.
    fn until_changed(&mut self, count: usize) {
        self.until(|app| app.view.bench.changes.count() == count);
        self.draw(30);
    }

    fn draft(&self) -> &Draft {
        &self.window.state.view.bench.draft
    }

    fn until_prompt(&mut self, id: &str, ready: impl Fn(&Prompt<'_>) -> bool) {
        self.until(|app| app.view.bench.draft.prompt(id).is_some_and(|prompt| ready(&prompt)));
        self.draw(2);
    }

    fn until_number(&mut self, setting: &str, number: f64) {
        self.until(|app| app.view.bench.draft.get(setting).as_f64() == Some(number));
        self.draw(2);
    }

    /// The preset as it is on the disk.
    fn filed(&self, name: &str) -> Draft {
        let library = Library::open(self.home.root()).unwrap();
        Draft::of_preset(&library.preset(name).unwrap().expect("a preset"))
    }

    /// Picks something from a list.
    fn choose(&mut self, list: &str, option: &str) {
        self.window.click_by_role("combobox", list);
        self.draw(2);
        self.window.click_by_role("option", option);
        self.draw(2);
    }

    /// What a field reads that is written into by hand.
    fn reads(&self, field: &str) -> String {
        let elements = self.window.elements();
        let field = elements.iter().find(|one| one.path.rsplit('/').next() == Some(field)).expect("a field");
        field.text.clone().unwrap_or_default()
    }

    fn names(&self) -> Vec<String> {
        self.draft().prompts().map(|prompt| prompt.name.to_owned()).collect()
    }
}

#[test]
fn a_change_counts_at_once_and_is_kept_when_it_is_saved() {
    let mut real = Real::tuning();
    assert!(real.says("Saved") && real.says("24 of 25 on"));
    real.window.click_by_role("switch", "Send Pacing");
    real.until_changed(1);
    assert!(real.says("1 change") && real.says("23 of 25 on") && !real.says("Saved"));

    real.send("Go on.");
    let mut asked = real.home.provider.asked();
    let sent = asked.body["messages"].to_string();
    assert!(sent.contains("These rules are about slow burn.") && !sent.contains("These rules are about pacing."));
    asked.say("It does.");
    asked.end("stop");
    real.until_chat(|chat| chat.live.is_none());
    assert!(real.filed(LONG_EVENINGS).prompt(PACING).unwrap().on);

    real.click("Save");
    real.until_changed(0);
    assert!(real.says("Saved") && !real.has_button("Save"));
    assert!(!real.filed(LONG_EVENINGS).prompt(PACING).unwrap().on);
}

#[test]
fn a_prompt_is_written_where_it_opens_and_put_back() {
    let mut real = Real::tuning();
    let narrow = real.place("margin").unwrap();
    real.click("Pacing");
    real.draw(60);
    let wide = real.place("margin").unwrap();
    assert!(narrow[2] == 440.0 && wide[2] == 880.0, "{narrow:?} {wide:?}");
    let before = real.reads("prompt text");
    assert!(before.starts_with("These rules are about pacing."));

    real.window.click("prompt text");
    real.key(Key::Command('a'), true);
    real.type_in("Take your time.");
    real.until_prompt(PACING, |prompt| prompt.content == "Take your time.");
    real.until_changed(1);
    real.click("Changed · put back");
    real.until_changed(0);
    assert_eq!(real.reads("prompt text"), before);

    // Another one takes its place, and Escape closes that before it closes the preset.
    real.press("rail", "Slow Burn");
    assert!(real.reads("prompt text").starts_with("These rules are about slow burn."));
    real.key(Key::Escape, false);
    real.draw(60);
    assert_eq!(real.place("margin").unwrap()[2], 440.0);
    assert_eq!(real.window.state.margin.tool, Some(Tool::Preset));
    real.key(Key::Escape, false);
    assert_eq!(real.window.state.margin.tool, None);
}

#[test]
fn a_new_prompt_is_named_written_and_deleted() {
    let mut real = Real::tuning();
    real.click("Prompt");
    real.until_changed(1);
    let id = real.draft().prompts().last().unwrap().id.to_owned();
    // Its name is waiting to be typed over.
    real.type_in("Whose words");
    real.until_prompt(&id, |prompt| prompt.name == "Whose words");
    real.key(Key::Enter, false);
    real.type_in("Leave {{us");
    real.draw(2);
    real.key(Key::Enter, false);
    real.type_in(" alone.");
    real.until_prompt(&id, |prompt| prompt.content == "Leave {{user}} alone.");

    let editor = format!("editor of {id}");
    real.press(&editor, "Delete");
    real.press(&editor, "Click again to delete");
    real.until_changed(0);
    assert!(real.draft().prompt(&id).is_none() && real.place("rail").is_none());
}

#[test]
fn where_a_prompt_goes_is_a_sentence() {
    let mut real = Real::tuning();
    real.click("Pacing");
    real.draw(60);
    real.choose("Role", "assistant");
    real.until_prompt(PACING, |prompt| prompt.role == "assistant");
    real.choose("Position", "into the chat");
    real.until_prompt(PACING, |prompt| prompt.depth == Some(4));
    real.choose("Depth", "after the last message");
    real.until_prompt(PACING, |prompt| prompt.depth == Some(0));
    real.window.click("prompt order");
    real.key(Key::Up, false);
    // Letters aren't an order.
    real.type_in("x");
    real.until_prompt(PACING, |prompt| prompt.order == 101.0);
    assert_eq!(real.reads("prompt order"), "101");

    real.click("Only on Continue");
    real.until(|app| app.view.bench.draft.only(PACING) == ["continue"]);
    real.send("Go on.");
    let mut asked = real.home.provider.asked();
    assert!(!asked.body["messages"].to_string().contains("These rules are about pacing."));
    asked.say("It does.");
    asked.end("stop");
    real.until_chat(|chat| chat.live.is_none());
    real.click("Only on Continue");
    real.until(|app| app.view.bench.draft.only(PACING).is_empty());
    real.send("And on.");
    let asked = real.home.provider.asked();
    let messages = asked.body["messages"].as_array().unwrap();
    let pacing = messages.iter().position(|one| one["content"].to_string().contains("rules are about pacing."));
    let pacing = pacing.expect("it is sent");
    assert_eq!(messages[pacing]["role"], "assistant");
    assert!(messages[pacing - 1]["content"].to_string().contains("And on."));
}

#[test]
fn a_number_is_typed_stepped_or_slid() {
    let mut real = Real::tuning();
    let retype = |real: &mut Real, text: &str| {
        real.window.click("temperature");
        real.key(Key::Command('a'), true);
        real.type_in(text);
    };
    // On its way to a half it is left as it was typed.
    retype(&mut real, "0.");
    real.until_number("temperature", 0.0);
    assert_eq!(real.reads("temperature"), "0.");
    real.type_in("5x");
    real.until_number("temperature", 0.5);
    real.key(Key::Up, false);
    real.until_number("temperature", 0.51);
    assert_eq!(real.reads("temperature"), "0.51");

    // More than there is becomes the most there is, once somebody is done with it.
    retype(&mut real, "9");
    real.until_number("temperature", 2.0);
    assert_eq!(real.reads("temperature"), "9");
    real.key(Key::Tab, false);
    real.draw(2);
    assert_eq!(real.reads("temperature"), "2");
    retype(&mut real, "-");
    real.key(Key::Tab, false);
    real.draw(2);
    assert_eq!(real.reads("temperature"), "2");

    real.window.focus_by_role("slider", "Temperature");
    real.key(Key::Left, false);
    real.until_number("temperature", 1.99);
    assert_eq!(real.reads("temperature"), "1.99");
    real.click("Put Temperature back");
    real.until_changed(0);
    assert_eq!(real.reads("temperature"), "0.95");
}

#[test]
fn a_prompt_is_moved_by_hand_or_by_keyboard() {
    let mut real = Real::tuning();
    assert_eq!(real.names()[1..4], ["Style", "Pacing", "Slow Burn"]);
    real.window.focus_by_role("button", "Move Style");
    for key in [Key::Text(" ".into()), Key::Down, Key::Text(" ".into())] {
        real.key(key, false);
    }
    real.until_changed(1);
    assert_eq!(real.names()[1..4], ["Pacing", "Style", "Slow Burn"]);
    // Reverting would do the same.
    assert!(!real.has_button("Order"));
    real.window.click_by_role("switch", "Send Dialogue");
    real.until_changed(2);
    real.click("Order");
    real.until_changed(1);
    assert_eq!(real.names()[1..4], ["Style", "Pacing", "Slow Burn"]);

    // From where the third one is to where the second one is.
    let grip = |real: &Real, id: &str| {
        let [left, top, wide, tall] = real.place(&format!("prompts-handle-{id}")).unwrap();
        [left + wide / 2.0, top + tall / 2.0]
    };
    let (from, to) = (grip(&real, SLOW_BURN), grip(&real, PACING));
    real.window.pointer_down(from[0], from[1]);
    for step in 1..=10 {
        real.window.pointer_move(from[0], from[1] + (to[1] - from[1] - 6.0) * step as f32 / 10.0);
        real.draw(2);
    }
    real.window.pointer_up(from[0], to[1] - 6.0);
    real.until_changed(2);
    assert_eq!(real.names()[1..4], ["Style", "Slow Burn", "Pacing"]);
    real.click("Revert");
    real.until_changed(0);
    assert_eq!(real.names()[1..4], ["Style", "Pacing", "Slow Burn"]);
}

#[test]
fn a_preset_is_renamed_copied_picked_and_deleted() {
    let mut real = Real::tuning();
    real.click("Rename preset");
    real.type_in("Short Evenings");
    real.key(Key::Enter, false);
    let named = |real: &mut Real, name: &str| {
        real.until(|app| app.view.bench.name.as_deref() == Some(name));
        real.draw(2);
    };
    named(&mut real, "Short Evenings");
    real.click("Duplicate preset");
    named(&mut real, "Short Evenings (copy)");
    assert!(real.says("Duplicated as “Short Evenings (copy)”"));
    real.choose("Preset", "Short Evenings");
    named(&mut real, "Short Evenings");
    real.click("Delete preset");
    real.click("Click again to delete the preset");
    named(&mut real, "Short Evenings (copy)");
    assert_eq!(*real.window.state.view.bench.names, ["Short Evenings (copy)"]);
}

#[test]
fn what_is_written_around_a_chat_is_folded_away() {
    let mut real = Real::tuning();
    assert!(real.place("continue_nudge_prompt").is_none());
    real.press("how it is sent", "Continue");
    real.window.click("continue_nudge_prompt");
    real.type_in("!");
    real.until_changed(1);
    let nudge = real.draft().get("continue_nudge_prompt").as_str().unwrap().to_owned();
    assert!(nudge.contains('!') && nudge.len() > 10, "{nudge}");
    // Shut again, a dot says that something in it is different.
    real.press("how it is sent", "Continue");
    real.draw(60);
    assert!(real.place("continue_nudge_prompt").is_none());

    real.click("Formatting");
    real.choose("Names in prompt", "None");
    real.until_changed(2);
    assert_eq!(real.draft().get("names_behavior"), &Value::from(-1));
    real.click("Save");
    real.until_changed(0);
    assert!(js::truthy(real.filed(LONG_EVENINGS).get("names_behavior")));
}
