//! Made-up cards in the Studio.

use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::Duration;

use rune::Tx;
use wackchatter_engine::studio::Greeting;
use wackchatter_engine::{Command, Craft, Engine, Folders, Leaf, Pictures, Shelve, Tome, View};
use wackchatter_library::sample;
#[cfg(test)]
use wackchatter_story::card::work::Update;
use wackchatter_story::card::work::{Edit, Section};

use super::fresh_folder;
use crate::app::App;
use crate::popup::{Pane, Popup};
use crate::studio;

/// The one with something in every section.
const ARCHIVIST: &str = "The Archivist.png";

/// Shows every card.
pub fn desk(app: &mut App) {
    show(app, None, Vec::new());
}

/// Shows a part of the card that has something in every one of them, and some of it changed.
pub fn section(app: &mut App, section: Section) {
    let change = |edit| Command::Studio(Craft::Edit(edit));
    let mut does = vec![
        change(Edit::Text("personality", "Patient. Exact. More than a little lonely.".into())),
        change(Edit::Text(
            "system_prompt",
            "{{original}}\n\nWrite {{char}} as somebody who has {{al}} the time.".into(),
        )),
        change(Edit::Text("character_version", "1.3".into())),
        change(Edit::AddGreeting("The lamp is out, and {{user}} has the matches.".into())),
    ];
    if section == Section::Lorebook {
        does.push(Command::Lore(Shelve::Look(Some(Leaf { book: Some(Tome::Studio), entry: Some(0) }))));
    }
    show(app, Some(ARCHIVIST), does);
    app.show_section(section);
    app.show(app.view.clone());
}

/// Shows a card with this about somebody.
pub fn about(app: &mut App, says: &str) {
    show(app, Some(ARCHIVIST), vec![Command::Studio(Craft::Edit(Edit::Text("description", says.into())))]);
    app.show_section(Section::Definition);
    app.show(app.view.clone());
}

/// Shows somebody who writes in a hurry, and a macro that nothing knows.
pub fn misspelled(app: &mut App) {
    let says = "She keeps the archive in the celler and has definately read all of it. People loose things and come to \
                {{chr}}, whose memory is beter then its catalogue.\n\nShe wont lend {{user}} a book, but she will read \
                it out loud, untill the candle is gone.";
    about(app, says);
}

/// Shows far more cards than anybody has, or a part of one with at least twice as much on it as the
/// largest there are.
#[cfg(test)]
pub fn endless(app: &mut App, section: Option<Section>) {
    const PROSE: &str = "She keeps the *good* ink for people who lie well. “You’ll want the grey paper, {{user}},” says \
                         {{char}}, and has it out before anybody has said what for. It is **not** a kindness: grey \
                         hides a second thought, and there is always a second thought.\n\n";
    let change = |edit| Command::Studio(Craft::Edit(edit));
    let says = "<START>\n{{user}}: Is it haunted?\n{{char}}: “It’s *damp*. People mix the two up.”\n".repeat(20);
    let mut does = vec![
        change(Edit::Text("description", PROSE.repeat(200))),
        change(Edit::Text("first_mes", PROSE.repeat(100))),
        change(Edit::Text("mes_example", says)),
        change(Edit::List("tags", (0..24).map(|n| format!("tag {n}")).collect())),
    ];
    does.extend((0..30).map(|_| change(Edit::AddGreeting(PROSE.repeat(8)))));
    does.extend((0..10).map(|n| change(Edit::AddUpdate(Update { label: format!("1.{n}"), text: PROSE.repeat(2) }))));
    does.extend((0..150).map(|_| Command::Lore(Shelve::Add(Tome::Studio))));
    if section == Some(Section::Lorebook) {
        does.push(Command::Lore(Shelve::Look(Some(Leaf { book: Some(Tome::Studio), entry: Some(0) }))));
    }
    let Some(section) = section else {
        show(app, None, Vec::new());
        let mut view = app.view.clone();
        let many = (0..30).flat_map(|n| view.people.iter().map(move |person| (n, person)));
        let many = many.map(|(n, person)| {
            let mut person = (**person).clone();
            person.card = format!("{n} {}", person.card).into();
            Arc::new(person)
        });
        view.people = many.collect::<Vec<_>>().into();
        return app.show(view);
    };
    show(app, Some(ARCHIVIST), does);
    app.show_section(section);
    app.show(app.view.clone());
}

/// Shows a greeting as a chat would.
pub fn reading(app: &mut App) {
    show(app, Some(ARCHIVIST), vec![Command::Studio(Craft::Read(Some(Greeting::First)))]);
    app.show_section(Section::Greetings);
    app.read_greeting_as(true);
}

/// Shows another greeting than the first message.
pub fn greeting(app: &mut App) {
    section(app, Section::Greetings);
    app.pick_greeting(Greeting::Other(1));
}

/// Shows what was changed.
pub fn changes(app: &mut App) {
    section(app, Section::Definition);
    app.popup = Some(Popup::Island(Pane::Changes));
}

/// Shows every card, and one of them isn't saved yet.
pub fn waiting(app: &mut App) {
    let change = Command::Studio(Craft::Edit(Edit::Text("personality", "Patient. Exact.".into())));
    let look = Command::Studio(Craft::Open(Some(ARCHIVIST.into())));
    show(app, None, vec![look, change, Command::Studio(Craft::Open(None))]);
    app.show(app.view.clone());
}

/// Asks what to do with the changes before somebody goes on in the Co-Creator.
pub fn handing(app: &mut App) {
    section(app, Section::Definition);
    app.popup = Some(Popup::SaveFirst);
}

/// Shows a card beside the settings.
pub fn settings(app: &mut App) {
    section(app, Section::Metadata);
    app.open_tool(Some(crate::margin::Tool::Settings), &mut Tx::default());
}

/// Shows the way to another card.
pub fn finding(app: &mut App) {
    section(app, Section::Definition);
    app.search(&mut Tx::default());
}

fn show(app: &mut App, open: Option<&str>, does: Vec<Command>) {
    let (view, pictures) = read(open, does);
    app.pictures = Some(pictures);
    // Another library than the last one begins with nothing open.
    app.show(view.clone());
    app.studio.here = true;
    app.show(view);
}

fn read(open: Option<&str>, does: Vec<Command>) -> (View, Arc<Pictures>) {
    let root = fresh_folder();
    sample::write(&root, false).expect("a made-up library");
    sample::village(&root).expect("a village");
    let (wake, woken) = channel();
    let engine = Engine::start(Folders::default(), move || _ = wake.send(()));
    engine.send(Command::OpenLibrary(root.clone()));
    engine.send(Command::Studio(Craft::Look(true)));
    let mut told = engine.send(Command::Studio(Craft::Open(open.map(Into::into))));
    for one in does {
        told = engine.send(one);
    }
    let (mut seen, mut view) = (0, View::default());
    let drawn = |view: &View| view.people.iter().all(|person| person.who.portrait.is_some());
    let ready = |view: &View| {
        let there = view.studio.last.is_some() && view.studio.open.is_some() == open.is_some();
        there && drawn(view) && view.heard >= told && view.vocabulary.is_some()
    };
    while !ready(&view) {
        woken.recv_timeout(Duration::from_secs(30)).expect("the engine went quiet");
        if let Some(newer) = engine.newer(seen) {
            (seen, view) = newer;
        }
    }
    let pictures = Arc::clone(engine.pictures());
    let mut asked = 0;
    for person in view.people.iter() {
        for cut in studio::cuts() {
            if pictures.get(&person.facts.path, person.facts.modified, cut).is_none() {
                asked += 1;
                while pictures.made() < asked {
                    woken.recv_timeout(Duration::from_secs(30)).expect("the pictures never came");
                }
            }
        }
    }
    drop(engine);
    let _ = std::fs::remove_dir_all(&root);
    (view, pictures)
}
