//! Links that somebody follows here from another app.

use std::path::Path;

use serde_json::json;
use wackchatter_library::sample::{FERRY_LOG, LAMP_ROOM};

use super::common::Home;
use super::replies::Real;
use crate::app::App;
use crate::margin::Tool;

const SIZE: (f32, f32) = (1280.0, 860.0);

impl Real {
    /// Follows a link to something in this library.
    fn follows(&mut self, to: &str) {
        let link = format!("wackchatter://open?library={}{to}", self.goes_by().replace(':', "%3A"));
        self.window.update(|app, tx| app.follow_link(&link, tx));
    }

    fn goes_by(&self) -> String {
        self.window.state.view.safe.goes_by.clone()
    }

    /// Whether nothing is told, once there was time to.
    fn is_quiet(&mut self) -> bool {
        self.draw(3);
        !self.told()
    }

    /// Is told this, and has read it.
    #[track_caller]
    fn hears(&mut self, why: &str) {
        self.draw(3);
        assert!(self.told() && self.says(why), "{why}");
        self.click("Dismiss");
        self.draw(60);
    }
}

fn crafts(app: &App, card: &str) -> bool {
    app.is_crafting() && app.crafted().is_some_and(|crafted| *crafted.card == *card)
}

#[test]
fn a_link_opens_a_chat_or_somebodys_card() {
    let mut real = Real::new(LAMP_ROOM);
    real.follows(&format!("&chat={FERRY_LOG}"));
    real.until_chat(|chat| *chat.chat == *FERRY_LOG);
    // Out of a chat, and from one card to another.
    for card in ["Mira Vale.png", "The Archivist.png"] {
        real.follows(&format!("&character={}", card.replace(' ', "+")));
        real.until(|app| crafts(app, card));
    }
    // And back out of there.
    real.follows(&format!("&chat={LAMP_ROOM}"));
    real.until_chat(|chat| *chat.chat == *LAMP_ROOM);
    assert!(!real.window.state.is_crafting());
    // One to the library alone leaves everything as it is.
    real.follows("");
    assert!(real.is_quiet());
    assert_eq!(*real.chat().chat, *LAMP_ROOM);
}

#[test]
fn a_link_that_starts_the_app_waits_for_the_library() {
    let home = Home::new(&json!({}));
    let goes_by = wackchatter_library::Library::open(home.root()).unwrap().identity();
    let mut real = Real::begun(home.root(), home, |folders| folders, SIZE);
    let link = format!("wackchatter://open?library={goes_by}&character=Mira%20Vale.png");
    real.window.update(|app, tx| app.follow_link(&link, tx));
    assert!(!real.window.state.is_crafting(), "nothing can be opened yet");
    real.until(|app| crafts(app, "Mira Vale.png"));
    assert!(real.is_quiet());
}

#[test]
fn a_link_to_what_isnt_here_says_so_and_changes_nothing() {
    let mut real = Real::new(LAMP_ROOM);
    let cases = [
        ("&chat=nobody", "This chat isn’t in this library."),
        ("&character=Nobody.png", "This character isn’t in this library."),
    ];
    for (to, why) in cases {
        real.follows(to);
        real.hears(why);
    }
    let elsewhere = "wackchatter://open?library=another&character=Mira%20Vale.png";
    real.window.update(|app, tx| app.follow_link(elsewhere, tx));
    real.hears("This link belongs to another WackChatter library.");
    real.window.update(|app, tx| app.follow_link("wackchatter://delete?library=a", tx));
    assert!(real.is_quiet());
    assert_eq!(*real.chat().chat, *LAMP_ROOM);
}

#[test]
fn a_copy_that_lacks_something_leads_to_where_it_is_brought_up_to_date() {
    let copied = |root: &Path| {
        let stamp = json!({ "from": "/somewhere", "made": 0 });
        std::fs::write(root.join("wackchatter.json"), stamp.to_string()).unwrap();
    };
    let mut real = Real::prepared(LAMP_ROOM, &json!({}), SIZE, copied);
    real.follows("&character=Nobody.png");
    real.draw(3);
    assert!(real.told() && real.says("If it is newer than your copy"));
    real.click("Open");
    real.until(|app| app.margin.tool == Some(Tool::Settings));
    real.draw(30);
    assert!(real.has_button("Bring it up to date"));
}

#[test]
fn a_link_that_leads_somewhere_takes_back_what_the_last_one_said() {
    let mut real = Real::new(LAMP_ROOM);
    real.follows("&character=Nobody.png");
    real.draw(3);
    assert!(real.told());
    real.follows("&character=Mira%20Vale.png");
    real.until(|app| crafts(app, "Mira Vale.png"));
    assert!(real.is_quiet());
}
