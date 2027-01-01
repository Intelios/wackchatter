//! Made-up sessions with the Co-Creators.

use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use wackchatter_engine::cocreator::{Kind, Room};
#[cfg(test)]
use wackchatter_engine::session::Part;
use wackchatter_engine::session::{Drafting, Session, Talk, Writing, sample as sessions};
use wackchatter_engine::{Cached, Command, Engine, Folders, Prompt, Sit, View};
use wackchatter_library::sample;
use wackchatter_story::draft::{Change, Clash};
use wackchatter_story::marks::marked;

use super::fresh_folder;
use crate::app::App;
use crate::cocreator;

/// Shows the made-up sessions, or one of them.
pub fn show(app: &mut App, open: Option<&str>) {
    let (mut view, pictures) = read(open);
    let market = super::market();
    let opus = super::opus(&market);
    if let Some(session) = &mut view.session {
        let session = Arc::make_mut(session);
        session.model.clone_from(&opus);
        Arc::make_mut(&mut session.side).model.clone_from(&opus);
        if let Some(trials) = &mut session.trials {
            let trials = Arc::make_mut(trials);
            (trials.model, trials.blocked) = (opus.clone(), None);
        }
        // As far as somebody gets in an hour with a large card.
        session.room = Room { used: 61_400, fixed: 9_800, summary: 0, holds: Some(200_000) };
        let share = |cached| Prompt { prompt: 61_400, cached };
        session.cached = Some(Cached { last: share(59_100), lately: share(56_200), replies: 7 });
    }
    let desk = Arc::make_mut(&mut view.desk);
    Arc::make_mut(&mut desk.workshop).side.clone_from(&opus);
    desk.creator = opus;
    view.market = Arc::new(market);
    app.pictures = Some(pictures);
    // Another library than the last one begins with nothing open.
    app.show(view.clone());
    app.cocreator.here = true;
    app.show(view);
}

fn read(open: Option<&str>) -> (View, Arc<wackchatter_engine::Pictures>) {
    let root = fresh_folder();
    sample::write(&root, false).expect("a made-up library");
    sample::village(&root).expect("a village");
    sessions::write(&root).expect("some sessions");
    let (wake, woken) = channel();
    let engine = Engine::start(Folders::default(), move || _ = wake.send(()));
    engine.send(Command::OpenLibrary(root.clone()));
    engine.send(Command::Sessions(Sit::Look));
    let mut told = 0;
    if let Some(id) = open {
        told = engine.send(Command::Sessions(Sit::Open(id.into())));
    }
    let (mut seen, mut view) = (0, View::default());
    let ready = |view: &View| {
        let there = view.sessions.len() >= 4 && !view.people.is_empty() && view.heard >= told;
        there && view.vocabulary.is_some() && view.session.as_ref().map(|session| &*session.id) == open
    };
    while !ready(&view) {
        woken.recv_timeout(Duration::from_secs(30)).expect("the engine went quiet");
        if let Some(newer) = engine.newer(seen) {
            (seen, view) = newer;
        }
    }
    let pictures = Arc::clone(engine.pictures());
    let mut asked = 0;
    let faces = view.sessions.iter().filter_map(|line| line.face.clone()).collect::<Vec<_>>();
    for face in faces {
        for cut in cocreator::cuts() {
            // The same one may be asked for twice, and is only cut once.
            if pictures.get(&face.path, face.changed, cut).is_none() {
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

/// Changes something about the session that is open.
fn with(app: &mut App, change: impl FnOnce(&mut Session)) {
    let mut view = app.view.clone();
    change(Arc::make_mut(view.session.as_mut().expect("a session")));
    app.show(view);
}

/// A card with a changelog that has just got another entry, and with everything a text can have in it.
pub fn changelog(app: &mut App) {
    show(app, Some(sessions::LETTERS));
    with(app, |session| {
        let mut draft = (*session.draft).clone();
        let mut put =
            |place: &str, after: Value| draft.make(&Change { place: place.into(), before: Value::Null, after });
        for place in ["personality", "scenario", "entries", "tags", "greetings"] {
            put(place, Value::Null);
        }
        put(
            "description",
            json!(
                "## Appearance\n**Age:** 51. Ink to the second knuckle.\n* a grey shawl\n* *three* pairs of glasses, \
                 one of them hers\n\n## Voice\nDry, and never loud. “You’ll want that in blue ink,” she says, *as if \
                 {{user}} had asked*, and `INK` stays as it is."
            ),
        );
        put("updates", json!(["new-9", "1"]));
        put("update/new-9/label", json!("1.1"));
        put("update/new-9/text", json!("She is less polite, and the chat starts in her shop."));
        put("update/1/label", json!("3 Dec 2026"));
        put("update/1/text", json!("First version."));
        put("creator", json!("Sam"));
        put("character_version", json!("1.1"));
        let new = |place: &str| wackchatter_engine::session::Lit {
            place: place.into(),
            before: Value::Null,
            bits: Vec::new().into(),
            edits: vec![9],
            undone: Vec::new(),
        };
        session.marks = ["update/new-9/label", "update/new-9/text"].map(new).to_vec().into();
        session.draft = Arc::new(draft);
    });
}

/// While the first message is written anew.
pub fn writing(app: &mut App) {
    const SO_FAR: &str = "“I’ve signed it for you already. You have a lovely hand.” Hester blows on the ink and turns \
                          the page around";
    show(app, Some(sessions::LETTERS));
    with(app, |session| {
        let old = session.draft.text("first_mes").to_owned();
        let old = session
            .marks
            .iter()
            .find(|lit| &*lit.place == "first_mes")
            .map_or(old, |lit| lit.before.as_str().unwrap_or_default().to_owned());
        let mut draft = (*session.draft).clone();
        draft.make(&Change { place: "first_mes".into(), before: Value::Null, after: json!(SO_FAR) });
        session.draft = Arc::new(draft);
        session.marks = session.marks.iter().filter(|lit| &*lit.place != "first_mes").cloned().collect();
        session.changes = 2;
        let mut talk = session.talk.to_vec();
        if let Some(Talk::Them(said)) = talk.last_mut() {
            let said = Arc::make_mut(said);
            // It has only got as far as the first two changes.
            said.parts.pop();
            if let Some(wackchatter_engine::session::Part::Did(chips)) = said.parts.last_mut() {
                chips.pop();
            }
            said.edits.pop();
        }
        session.talk = talk.into();
        session.live = Some(Arc::new(Drafting {
            began: Instant::now(),
            thoughts: "".into(),
            text: "".into(),
            writing: Some(Writing {
                place: Some("first_mes".into()),
                label: Some("First message".into()),
                bits: marked("", SO_FAR).into(),
                instead_of: Some(old.into()),
                is_whole: false,
            }),
            written: Vec::new(),
            again: None,
            folding: false,
        }));
    });
}

/// What was changed here and in the library at once.
pub fn clashing(app: &mut App) {
    show(app, Some(sessions::LETTERS));
    with(app, |session| {
        assert_eq!(session.kind, Kind::Card);
        let here = session.draft.get("first_mes").clone();
        session.clashes = vec![
            Clash {
                place: "first_mes".into(),
                here,
                there: json!("The bell over the door has been broken since spring. “You’ll have to knock,” says Hester, not looking up."),
            },
            Clash {
                place: "personality".into(),
                here: session.draft.get("personality").clone(),
                there: json!("Warm, patient, observant, and a terrible liar."),
            },
        ]
        .into();
    });
    app.cocreator.keep("personality");
}

/// A session as long as nobody has had one yet, about a card with a great deal on it.
#[cfg(test)]
pub fn endless(app: &mut App, id: &str) {
    const PROSE: &str = "She keeps the *good* ink for people who lie well. “You’ll want the grey paper,” says Hester, \
                         and has it out before anybody has said what for. It is **not** a kindness: grey hides a second \
                         thought, and there is always a second thought.";
    let page = [PROSE; 3].join("\n\n");
    show(app, Some(id));
    with(app, |session| {
        let (mut talk, mut line) = (Vec::new(), 0);
        for turn in 0..120 {
            for one in session.talk.iter().take(2) {
                line += 1;
                talk.push(match one {
                    Talk::Them(said) => {
                        let mut said = (**said).clone();
                        (said.turn, said.line) = (turn, line);
                        said.parts.push(Part::Said(page.as_str().into()));
                        Talk::Them(Arc::new(said))
                    }
                    Talk::You { text, at, .. } => {
                        Talk::You { turn, line, text: Arc::clone(text), given: None, at: *at }
                    }
                    Talk::Summed { text, .. } => Talk::Summed { line, text: Arc::clone(text) },
                });
            }
        }
        session.talk = talk.into();
        if session.kind == Kind::Card {
            let mut draft = (*session.draft).clone();
            let mut write = |place: &str, after: Value| {
                draft.make(&Change { place: place.into(), before: Value::Null, after });
            };
            write("description", json!([PROSE; 12].join("\n\n")));
            write("first_mes", json!([PROSE; 24].join("\n\n")));
            session.draft = Arc::new(draft);
        }
    });
}

/// Has it write this much of a new first message, and say as much.
#[cfg(test)]
pub fn writes(app: &mut App, so_far: &str) {
    with(app, |session| {
        let description = session.draft.text("description").to_owned();
        let whole = Writing {
            place: Some("description".into()),
            label: Some("Description".into()),
            bits: marked("", &description).into(),
            instead_of: Some(description.as_str().into()),
            is_whole: true,
        };
        session.live = Some(Arc::new(Drafting {
            began: Instant::now(),
            thoughts: "".into(),
            text: so_far.into(),
            writing: Some(Writing {
                place: Some("first_mes".into()),
                label: Some("First message".into()),
                bits: marked("", so_far).into(),
                instead_of: None,
                is_whole: false,
            }),
            written: vec![whole],
            again: None,
            folding: false,
        }));
    });
}
