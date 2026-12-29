//! The Arena in the window: a round goes by the keyboard and tells nobody who wrote what before it is
//! decided, and everything 3.3 had there is found where it was.

use std::sync::Arc;

use rune::Key;
use serde_json::{Value, json};
use wackchatter_engine::arena::Arena as Shown;
use wackchatter_library::sample;
use wackchatter_story::arena::Verdict;

use super::common::Home;
use super::replies::Real;
use crate::app::App;
use crate::arena::Screen;

const MIRA: &str = "Mira Vale.png";
const SIZE: (f32, f32) = (1440.0, 900.0);

fn pool(names: &[&str]) -> Value {
    let one = |name: &&str| {
        json!({ "id": name, "name": format!("Model {name}"), "enabled": true,
                "model": { "connectionId": "here", "modelId": format!("maker/{name}") } })
    };
    names.iter().map(one).collect()
}

/// Four models, one card and one line.
fn settings() -> Value {
    json!({ "arena": {
        "contenders": pool(&["a", "b", "c", "d"]),
        "probes": [{ "id": "p", "text": "*waves* Well, {{char}}?" }],
        "cardPool": [MIRA],
    }})
}

impl Real {
    /// The app as it opens, and then this part of the Arena.
    fn playing(settings: &Value, size: (f32, f32), screen: Screen) -> Self {
        let home = Home::new(settings);
        let mut real = Self::begun(home.root(), home, |folders| folders, size);
        real.until(|app| app.is_home() && !app.view.people.is_empty());
        real.does(|app, tx| {
            app.come_to_arena(tx);
            app.show_arena(screen);
        });
        real.until(|app| app.is_in_arena() && app.follows_arena());
        real.draw(30);
        real
    }

    fn arena(&self) -> Arc<Shown> {
        self.window.state.view.arena.clone().expect("the Arena")
    }

    /// Goes on until everything that was pressed was done, and is there to see.
    #[track_caller]
    fn played(&mut self) -> Arc<Shown> {
        self.until(App::follows_arena);
        self.draw(20);
        self.arena()
    }

    /// Has everybody who was asked say this, and waits until it can be read.
    #[track_caller]
    fn answered(&mut self, says: &[&str]) -> Arc<Shown> {
        self.until(|app| app.view.arena.as_ref().is_some_and(|shown| shown.busy));
        for text in says {
            let mut asked = self.home.provider.asked();
            asked.say(text);
            asked.end("stop");
        }
        self.until(|app| app.view.arena.as_ref().is_some_and(|shown| !shown.busy));
        self.draw(20);
        self.arena()
    }

    fn letter(&mut self, letter: &str) {
        self.key(Key::Text(letter.into()), false);
    }

    fn tab(&mut self, screen: Screen) {
        self.window.click_by_role("tab", screen.name());
        self.draw(20);
    }

    /// Whether any of them is named anywhere in the window.
    fn names_anybody(&self) -> bool {
        self.says("Model ") || self.says("maker/")
    }
}

#[test]
fn a_round_goes_by_the_keyboard_and_names_nobody_before_the_vote() {
    let home = Home::new(&settings());
    let mut real = Real::begun(home.root(), home, |folders| folders, SIZE);
    real.until(|app| app.is_home() && !app.view.people.is_empty());
    real.draw(30);
    real.button("Arena");
    real.until(|app| app.is_in_arena() && app.follows_arena());
    real.draw(30);
    assert!(real.says("Leaderboard") && real.says("4 models"));

    real.tab(Screen::Bench);
    assert!(real.there("button", "Start a round"));
    real.key(Key::Enter, false);
    let shown = real.answered(&["The *first* thing.", "Another thing."]);
    assert!(real.says("The first thing.") && real.says("Another thing."));
    assert!(real.says("Well, Mira Vale?"), "the line as it was asked");
    assert!(!real.names_anybody());

    // Return does nothing yet, and a vote says who they were.
    real.key(Key::Enter, false);
    assert_eq!(real.played().blind.bout, shown.blind.bout);
    real.letter("1");
    let shown = real.played();
    assert_eq!((shown.blind.verdict, shown.rounds), (Some(Verdict::Left), 1));
    let by = |side: usize| shown.blind.bout.as_ref().unwrap().sides[side].by.clone().unwrap().contender;
    for side in [0, 1] {
        assert!(real.says(&format!("Model {}", by(side))));
    }
    assert!(real.there("button", "Next round") && real.says("1 round"));
    // The ratings count up to where they are going.
    real.draw(60);
    assert!(real.says("1516") && real.says("1484"));

    // The next one can be stopped, and gone past.
    real.key(Key::Enter, false);
    real.until(|app| app.view.arena.as_ref().is_some_and(|shown| shown.busy));
    let _waiting = [real.home.provider.asked(), real.home.provider.asked()];
    real.draw(10);
    assert!(!real.names_anybody(), "whoever was in the last one is gone from the window");
    real.key(Key::Escape, false);
    real.until(|app| app.view.arena.as_ref().is_some_and(|shown| !shown.busy));
    real.draw(20);
    real.letter("3");
    assert_eq!(real.played().rounds, 1, "there is nothing to choose from");
    // One of them can be asked again, but nobody has to.
    real.window.click_by_role_in("A", "button", "Try again");
    real.until(|app| app.view.arena.as_ref().is_some_and(|shown| shown.busy));
    let _again = real.home.provider.asked();
    real.key(Key::Escape, false);
    real.until(|app| app.view.arena.as_ref().is_some_and(|shown| !shown.busy));
    real.draw(20);
    real.button("Skip this round");
    real.answered(&["One.", "Two."]);
    real.letter("0");
    assert_eq!(real.played().blind.visit[..], [Verdict::Left, Verdict::Bad]);

    // Both are on the board, and open again from there.
    real.tab(Screen::Board);
    assert!(real.says("2 blind rounds"));
    let first = Arc::clone(&real.arena().board.replay.rounds[0].id);
    real.does(|app, tx| app.open_round(&first, tx));
    real.until(|app| app.view.arena.as_ref().is_some_and(|shown| shown.reads.is_some()));
    real.draw(40);
    assert!(real.says("Round 1 · Mira Vale") && real.says("The first thing."));
    real.button("Close");
    assert!(real.played().reads.is_none());
}

#[test]
fn models_are_compared_by_name() {
    let mut real = Real::playing(&settings(), SIZE, Screen::Bench);
    real.window.click_by_role("switch", "Blind");
    real.draw(20);
    assert!(real.says("Side by side, names showing"));
    real.window.click_by_role("combobox", "Character");
    real.draw(10);
    real.type_in("arch");
    real.draw(5);
    assert!(!real.there("option", "Mira Vale"));
    real.window.click_by_role("option", "The Archivist");
    real.draw(10);
    real.retype("the cue they all answer", "Who goes there?");
    real.window.click_by_role("checkbox", "Model c");
    real.draw(5);
    real.button("Run");
    let shown = real.answered(&["Me.", "Me.", "Me."]);
    assert_eq!((shown.bench.len(), shown.bench[0].sides.len(), shown.rounds), (1, 3, 0), "nothing here is scored");
    assert_eq!((&*shown.bench[0].card, &*shown.bench[0].cue), ("The Archivist.png", "Who goes there?"));
    // A letter is no vote, and one of them can be asked again.
    real.letter("1");
    real.window.click_by_role_in("column 1", "button", "Run this one again");
    let shown = real.answered(&["Nobody."]);
    assert_eq!((shown.bench.len(), shown.rounds), (1, 0));
    assert!(real.says("Nobody."));
}

#[test]
fn a_tournament_is_played_to_its_end() {
    let mut real = Real::playing(&settings(), SIZE, Screen::Cups);
    real.window.click("new tournament");
    real.draw(20);
    real.retype("tournament name", "The spring cup");
    real.button("Draw the bracket");
    let shown = real.played();
    assert_eq!((shown.cups.list.len(), &*shown.cups.list[0].tournament.name), (1, "The spring cup"));
    for played in 1..=3 {
        let place = if played == 3 { "match 1 0".to_owned() } else { format!("match 0 {}", played - 1) };
        real.window.click_by_role_in(&place, "button", "Fight · blind");
        real.answered(&["Yes.", "No."]);
        assert!(!real.says("maker/"));
        if played == 1 {
            // Both are asked once more, and then one of them has to win.
            real.letter("3");
            real.answered(&["Yes!", "No!"]);
            assert!(real.says("one of them must win"));
            real.letter("3");
            assert!(real.played().cups.fight.as_ref().unwrap().verdict.is_none());
        }
        real.letter("2");
        assert_eq!(real.played().cups.fight.as_ref().unwrap().verdict, Some(Verdict::Right));
        assert!(real.says("maker/"));
        real.key(Key::Enter, false);
        assert!(real.played().cups.fight.is_none());
        assert_eq!(real.arena().cups.list[0].tournament.matches.len(), played);
    }
    assert!(real.says("Won by Model "));

    real.button("Rename");
    real.draw(5);
    real.retype("what the tournament is called", "The autumn cup");
    real.key(Key::Enter, false);
    assert_eq!(&*real.played().cups.list[0].tournament.name, "The autumn cup");
    real.button("Delete");
    assert_eq!(real.played().cups.list.len(), 1, "the first press only asks");
    real.button("Delete it and its matches?");
    assert!(real.played().cups.list.is_empty());
}

#[test]
fn what_rounds_draw_from_is_set_up() {
    let mut real = Real::playing(&settings(), SIZE, Screen::Setup);
    real.window.click("new cue");
    real.type_in("\"Again?\"");
    real.key(Key::Enter, false);
    real.type_in("*nods*");
    real.key(Key::Enter, false);
    let cues = |shown: &Shown| shown.settings.cues.iter().map(|cue| cue.text.clone()).collect::<Vec<_>>();
    assert_eq!(cues(&real.played()), ["*waves* Well, {{char}}?", "\"Again?\"", "*nods*"]);
    real.window.click_by_role("switch", "Use cue 2");
    assert!(!real.played().settings.cues[1].on);
    real.window.click_by_role_in(
        &format!("row of cue {}", real.arena().settings.cues[1].id),
        "button",
        "Delete this cue",
    );
    real.draw(3);
    assert_eq!(real.arena().settings.cues.len(), 3, "the first press only asks");
    real.button("Click again to delete");
    assert_eq!(cues(&real.played()), ["*waves* Well, {{char}}?", "*nods*"]);

    real.window.click_by_role("checkbox", "The Archivist");
    assert_eq!(real.played().cards.len(), 2);
    real.window.click_by_role("switch", "Hold the replies until both finish");
    assert!(!real.played().settings.holds);

    // What is in the pool stands in the island.
    real.button("The pool");
    real.draw(30);
    real.window.click_by_role("switch", "Model b in the next rounds");
    assert_eq!(real.played().drawn().count(), 3);
    real.button("Remove Model a from the pool");
    assert_eq!(real.played().pool().count(), 4, "the first press only asks");
    real.button("Remove Model a from the pool");
    assert_eq!(real.played().pool().count(), 3);
    real.key(Key::Escape, false);
    real.draw(20);
    // It is written down a moment later.
    let kept = |real: &Real| real.home.settings()["arena"]["contenders"].as_array().map(Vec::len);
    let start = std::time::Instant::now();
    while kept(&real) != Some(3) {
        assert!(start.elapsed().as_secs() < 10, "it was never written down");
        real.draw(1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn somebody_comes_from_a_chat_and_goes_back_to_it_while_it_is_written() {
    let mut real = Real::with(sample::LAMP_ROOM, &settings());
    real.does(App::come_to_arena);
    real.until(|app| app.is_in_arena() && app.follows_arena());
    real.draw(20);
    real.tab(Screen::Bench);
    real.button("Start a round");
    real.until(|app| app.view.arena.as_ref().is_some_and(|shown| shown.busy));
    let asked = [real.home.provider.asked(), real.home.provider.asked()];
    real.button("Back to chat");
    real.until(|app| app.view.chat.as_ref().is_some_and(|chat| *chat.chat == *sample::LAMP_ROOM));
    real.draw(20);
    assert!(!real.window.state.is_in_arena() && !real.says("Leaderboard"));

    // It goes on, and is there to be decided when somebody comes again.
    for mut asked in asked {
        asked.say("Still here.");
        asked.end("stop");
    }
    real.does(App::come_to_arena);
    real.until(|app| app.is_in_arena() && app.follows_arena());
    real.tab(Screen::Bench);
    real.until(|app| app.view.arena.as_ref().is_some_and(|shown| !shown.busy));
    real.draw(20);
    assert!(real.says("Still here.") && !real.names_anybody());
}

#[test]
fn a_narrow_window_has_a_list_in_place_of_tabs() {
    let mut real = Real::playing(&settings(), (760.0, 520.0), Screen::Board);
    assert!(!real.there("tab", "Setup"));
    real.choose("Part of the Arena", "Setup");
    real.draw(20);
    assert!(real.says("Hold the writing") || real.says("HOLD THE WRITING"));
    assert!(real.window.state.is_in_arena());
}
