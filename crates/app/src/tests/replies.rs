//! A reply arriving, and what can be done with the messages there are.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use wackchatter_engine::{Command, Folders, Live, Row, Stage, Transcript, View};
use wackchatter_library::sample::LAMP_ROOM;
use wackchatter_story::prompt::Kind;

use super::FRAME;
use super::common::Home;
use crate::app::App;
use crate::chat::Way;
use crate::scenes::SCENES;

const SIZE: (f32, f32) = (1680.0, 1050.0);

/// A chat whose last message is a long reply, in several pieces: once with all of it there and still
/// being written, and once finished.
fn long_reply() -> (View, View) {
    let mut app = App::new();
    let (_, make) = SCENES.iter().find(|(name, _)| *name == "ferry").expect("a scene");
    make(&mut app);
    let mut finished = app.view.clone();
    let chat = finished.chat.as_mut().map(Arc::make_mut).expect("a chat");
    chat.rows = chat.rows[..3].into();
    let last = Arc::clone(&chat.rows[2]);
    assert!(last.pieces.len() > 1 && !last.yours);
    (writing(&finished, &last), finished)
}

/// The same chat while its last message isn't finished.
fn writing(finished: &View, last: &Arc<Row>) -> View {
    let mut view = finished.clone();
    let chat = view.chat.as_mut().map(Arc::make_mut).expect("a chat");
    chat.rows = chat.rows[..chat.rows.len() - 1].into();
    chat.live = Some(Arc::new(Live {
        number: 1,
        kind: Kind::Send,
        row: Some(Arc::clone(last)),
        draft: None,
        marks: (0..last.pieces.len() as u64).collect(),
        stage: Stage::Writing,
        words: 1,
        whole: false,
        since: Instant::now(),
        again: None,
        lore: Arc::default(),
    }));
    view
}

fn window(view: View) -> Runtime<App> {
    let mut app = App::new();
    app.show(view);
    crate::spec().with_init(move || app).headless_runtime(SIZE, Env::new(true, 2.0))
}

/// Draws this many frames, and says where every text of the last reply was in each.
fn frames(window: &mut Runtime<App>, count: usize, reply: &str) -> Vec<Vec<(String, f32)>> {
    let mut drawn = Vec::new();
    for _ in 0..count {
        window.frame(FRAME);
        let elements = window.elements();
        let texts = elements.iter().filter_map(|element| {
            // The first piece is called what the message is, and the others have their number added.
            let piece = element.path.split('/').find_map(|part| part.trim_start_matches("#!").strip_prefix(reply))?;
            let text = element.path.rsplit('/').next().filter(|name| name.starts_with('t') && name.len() < 4)?;
            Some((format!("{} {text}", piece.trim_start_matches("%2F")), element.rect[1]))
        });
        drawn.push(texts.collect());
    }
    drawn
}

/// Where everything of the reply is in one more frame.
fn next(window: &mut Runtime<App>, reply: &str) -> Vec<(String, f32)> {
    frames(window, 1, reply).pop().expect("a frame")
}

#[test]
fn a_finished_reply_stays_where_it_was() {
    let (writing, finished) = long_reply();
    let reply = finished.chat.as_ref().unwrap().rows[2].id.to_string();
    // Read at its end, and further up.
    for up in [0.0, 300.0] {
        let mut window = window(writing.clone());
        frames(&mut window, 60, &reply);
        window.wheel_xy(800.0, 500.0, 0.0, up);
        frames(&mut window, 60, &reply);
        assert_eq!(window.scroll_at_bottom(&reply), Some(up == 0.0));
        let before = next(&mut window, &reply);

        window.update_if(|app, tx| {
            app.show(finished.clone());
            tx.instant();
            true
        });
        // At its end, it makes room for the buttons under it.
        let settled = next(&mut window, &reply);
        let moved: Vec<_> = before
            .iter()
            .zip(&settled)
            .map(|((name, before), (now, after))| {
                assert_eq!(name, now);
                before - after
            })
            .collect();
        assert!(before.len() == settled.len() && moved.iter().all(|by| (by - moved[0]).abs() < 0.01), "{moved:?}");
        assert!(if up == 0.0 { (30.0..50.0).contains(&moved[0]) } else { moved[0] == 0.0 }, "{moved:?}");
        // The threads that measure it find nothing else.
        for later in frames(&mut window, 60, &reply) {
            assert_eq!(later, settled);
        }
    }
}

#[test]
fn the_end_of_a_growing_reply_stays_in_view_unless_somebody_scrolled_up() {
    let (writing, _) = long_reply();
    let live = |pieces: usize| {
        let mut view = writing.clone();
        let chat = view.chat.as_mut().map(Arc::make_mut).unwrap();
        let live = chat.live.as_mut().map(Arc::make_mut).unwrap();
        let mut row = Row::clone(live.row.as_ref().unwrap());
        row.pieces = row.pieces[..pieces].into();
        live.marks = (0..pieces as u64).map(|n| n + 10 * pieces as u64).collect();
        live.row = Some(Arc::new(row));
        view
    };
    let reply = writing.chat.as_ref().unwrap().live.as_ref().unwrap().row.as_ref().unwrap().id.to_string();
    for up in [0.0, 200.0] {
        let mut window = window(live(1));
        frames(&mut window, 60, &reply);
        window.wheel_xy(800.0, 500.0, 0.0, up);
        frames(&mut window, 60, &reply);
        let before = next(&mut window, &reply);
        window.update_if(|app, tx| {
            app.show(live(2));
            tx.instant();
            true
        });
        for _ in 0..10 {
            let now = next(&mut window, &reply);
            assert_eq!(window.scroll_at_bottom(&reply), Some(up == 0.0));
            if up > 0.0 {
                assert_eq!(now[..before.len()], before);
            }
        }
    }
}

/// The window with a real engine behind it, on a made-up library with a provider of its own.
pub struct Real {
    pub window: Runtime<App>,
    pub home: Home,
    woken: Receiver<()>,
}

impl Real {
    pub fn new(chat: &str) -> Self {
        Self::with(chat, &json!({ "revealReplies": "live" }))
    }

    pub fn with(chat: &str, settings: &Value) -> Self {
        Self::sized(chat, settings, SIZE)
    }

    pub fn sized(chat: &str, settings: &Value, size: (f32, f32)) -> Self {
        Self::prepared(chat, settings, size, |_| ())
    }

    /// The same, once something was done to the library.
    pub fn prepared(chat: &str, settings: &Value, size: (f32, f32), change: impl FnOnce(&Path)) -> Self {
        let home = Home::new(settings);
        change(&home.root());
        let mut real = Self::begun(home.root(), home, |folders| folders, size);
        real.window.state.send(Command::OpenChat(chat.into()));
        real.until(|app| app.view.chat.as_ref().is_some_and(|open| *open.chat == *chat));
        // Nobody is as quick as a test, so all of it has its height before anything is done with it.
        real.until(|app| !app.is_busy());
        real.draw(30);
        real
    }

    /// As it is when somebody opens the app: on the library in this folder, and in no chat.
    pub fn begun(root: PathBuf, home: Home, change: impl FnOnce(Folders) -> Folders, size: (f32, f32)) -> Self {
        let (wake, woken) = channel();
        let mut app = App::new();
        app.start(Some(root), change(home.folders()), Arc::new(move || _ = wake.send(())));
        let window = crate::wired(crate::spec().with_init(move || app)).headless_runtime(size, Env::new(true, 2.0));
        Self { window, home, woken }
    }

    pub fn draw(&mut self, frames: usize) {
        for _ in 0..frames {
            self.window.frame(FRAME);
        }
    }

    /// Goes on until this is so.
    #[track_caller]
    pub fn until(&mut self, ready: impl Fn(&App) -> bool) {
        let start = Instant::now();
        loop {
            self.draw(1);
            if ready(&self.window.state) {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "it never came to that");
            let _ = self.woken.recv_timeout(Duration::from_millis(10));
        }
    }

    #[track_caller]
    pub fn until_chat(&mut self, ready: impl Fn(&Transcript) -> bool) {
        self.until(|app| app.view.chat.as_ref().is_some_and(|chat| ready(chat)));
    }

    pub fn chat(&self) -> &Transcript {
        self.window.state.view.chat.as_ref().expect("a chat")
    }

    fn said(&self, message: &str) -> Arc<Row> {
        Arc::clone(self.window.state.row(message).expect("a message").1)
    }

    /// Presses a button of a message.
    pub fn press(&mut self, message: &str, button: &str) {
        self.window.click_by_role_in(message, "button", button);
        self.draw(2);
    }

    /// Presses the mouse here, and lets it go.
    pub fn press_at(&mut self, x: f32, y: f32) {
        self.window.pointer_down(x, y);
        self.window.pointer_up(x, y);
        self.draw(2);
    }

    pub fn key(&mut self, key: Key, cmd: bool) {
        self.window.key(KeyEvent { key, mods: Mods { cmd, ..Mods::default() } });
        self.draw(1);
    }

    /// Picks something from a list.
    pub fn choose(&mut self, list: &str, option: &str) {
        self.window.click_by_role("combobox", list);
        self.draw(2);
        self.window.click_by_role("option", option);
        self.draw(2);
    }

    /// What a field reads that is written into by hand.
    pub fn reads(&self, field: &str) -> String {
        // A place in a draft has slashes of its own, which Rune writes in another way.
        let name = |path: &str| path.rsplit('/').next().map(|name| name.trim_start_matches("#!").replace("%2F", "/"));
        let elements = self.window.elements();
        let field = elements.iter().find(|one| name(&one.path).as_deref() == Some(field)).expect("a field");
        field.text.clone().unwrap_or_default()
    }

    /// Writes this in a field in place of whatever is in it.
    pub fn retype(&mut self, field: &str, text: &str) {
        self.window.click(field);
        self.key(Key::Command('a'), true);
        self.key(Key::Backspace, false);
        self.type_in(text);
        self.draw(1);
    }
}

#[test]
fn a_message_is_edited_where_it_stands() {
    let mut real = Real::new(LAMP_ROOM);
    let was = real.said("lamp-16");

    // Escape leaves everything as it was.
    real.press("lamp-16", "Edit");
    real.key(Key::Text("x".into()), false);
    assert_eq!(&*real.window.state.edits[0].text.text, format!("{}x", was.source));
    real.key(Key::Escape, false);
    assert!(real.window.state.edits.is_empty());
    assert_eq!(real.said("lamp-16").source, was.source);

    real.press("lamp-16", "Edit");
    real.key(Key::Text("!".into()), false);
    real.key(Key::Enter, false);
    real.key(Key::Text("?".into()), false);
    let text = format!("{}!\n?", was.source);
    assert_eq!(&*real.window.state.edits[0].text.text, text, "return only starts a line");
    real.key(Key::Enter, true);
    real.until(|app| app.edits.is_empty());
    assert_eq!(*real.said("lamp-16").source, *text);
    real.home.stored_when(LAMP_ROOM, |chat| chat.messages[16].text() == text);
}

#[test]
fn deleting_takes_two_presses() {
    let mut real = Real::new(LAMP_ROOM);
    let count = real.chat().rows.len();
    real.press("lamp-16", "Delete");
    assert_eq!(real.window.state.armed.as_deref(), Some("lamp-16"));
    // Somebody who goes elsewhere has thought better of it.
    real.window.pointer_move(30.0, 900.0);
    real.draw(2);
    assert_eq!(real.window.state.armed, None);
    assert_eq!(real.chat().rows.len(), count);

    real.press("lamp-16", "Delete");
    real.press("lamp-16", "Click again to delete");
    real.until_chat(|chat| chat.rows.len() == count - 1);
    real.home.stored_when(LAMP_ROOM, |chat| chat.messages.len() == count - 1);
}

#[test]
fn a_message_is_hidden_and_a_chat_branches_from_its_menu() {
    let mut real = Real::new(LAMP_ROOM);
    real.press("lamp-15", "More: branch, hide");
    real.window.click_by_role("button", "Hide from the prompt");
    real.until_chat(|chat| chat.rows[15].hidden.is_some());
    assert!(real.window.state.popup.is_none());

    real.press("lamp-15", "More: branch, hide");
    real.window.click_by_role("button", "Branch from here");
    real.until_chat(|chat| *chat.chat != *LAMP_ROOM);
    assert_eq!(real.chat().rows.len(), 16);
}

#[test]
fn a_reply_is_written_again_and_stands_beside_the_old_one() {
    let mut real = Real::new(LAMP_ROOM);
    // There are three, and the first is showing.
    real.press("lamp-16", "Next alternative");
    real.until_chat(|chat| chat.rows[16].swipe == 1);
    real.press("lamp-16", "Next alternative");
    real.until_chat(|chat| chat.rows[16].swipe == 2);
    real.press("lamp-16", "Generate another alternative");
    let mut asked = real.home.provider.asked();
    real.until(|app| app.dots.is_some());
    asked.say("The stairs are ");
    real.until(|app| app.dots.is_none());
    asked.say("dry.");
    real.until_chat(|chat| chat.live.as_ref().is_some_and(|live| live.words == 4));
    asked.end("stop");
    real.until_chat(|chat| chat.live.is_none());
    let said = real.said("lamp-16");
    assert_eq!((said.swipe, said.swipes, &*said.text), (3, 4, "The stairs are dry."));
}

#[test]
fn a_reply_that_is_wanted_whole_is_dots_until_it_is_finished() {
    let mut real = Real::with(LAMP_ROOM, &json!({ "revealReplies": "finished" }));
    real.press("lamp-16", "Regenerate");
    let mut asked = real.home.provider.asked();
    asked.say("The stairs are dry.");
    real.until_chat(|chat| chat.live.as_ref().is_some_and(|live| live.words == 4));
    assert!(real.window.state.dots.is_some());
    let reply = real.chat().live.as_ref().and_then(|live| live.row.clone()).expect("a reply").id.clone();
    let way = |real: &Real| real.window.state.turned(&reply).map(|turn| turn.way);
    assert_eq!(way(&real), Some(Way::Next));
    asked.end("stop");
    real.until_chat(|chat| chat.live.is_none());
    assert!(real.window.state.dots.is_none());
    assert_eq!(way(&real), Some(Way::Whole));
}

#[test]
fn quitting_keeps_what_there_is_of_a_reply() {
    let mut real = Real::new(LAMP_ROOM);
    let count = real.chat().rows.len();
    real.press("lamp-16", "Regenerate");
    let mut asked = real.home.provider.asked();
    asked.say("The lamp goes");
    real.until_chat(|chat| chat.live.as_ref().is_some_and(|live| live.words == 3));
    real.window.request_quit(rune::QuitReason::User);
    real.draw(1);
    // It is on the disk by then, not a moment later.
    let stored = real.home.stored(LAMP_ROOM);
    assert_eq!((stored.messages.len(), stored.messages[16].text()), (count, "The lamp goes"));
}
