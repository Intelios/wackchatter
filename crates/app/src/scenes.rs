//! What `--snap` and the tests draw: made-up chats, read by the real engine.

pub mod crafting;
pub mod creating;
pub mod playing;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use jiff::Timestamp;
use rune::{PopupItem, PopupMenu, Tx};
use wackchatter_engine::cocreator::Kind as Making;
use wackchatter_engine::inspect::{Block, Change, Gone, Inspection, Line, Look, Mark, Outcome, Sheet, Sign, Source};
use wackchatter_engine::memory::{Recap, Remembering};
use wackchatter_engine::model::{Level, Own};
use wackchatter_engine::models::sample::market;
use wackchatter_engine::models::{Market, Running, Server};
use wackchatter_engine::session::sample as sessions;
use wackchatter_engine::{
    Act, Amend, Arrange, Beginning, Cached, ChatLine, Command, Cut, Effect, Engine, Folders, Hang, Leaf, Live, Offer,
    Older, Picked, Pictures, Prompt, Reasoning, Recast, Row, Safe, Shelve, Sketching, Stage, State, Tome, Transcript,
    Tune, View, Vocabulary,
};
use wackchatter_library::{Binned, Job, Library, Parcel, Spot, Verdict, sample};
use wackchatter_story::card::work::Section;
use wackchatter_story::js;
use wackchatter_story::lore::{Fired, Lore, Owner, Placement, Reason, Skipped, Which, Why};
use wackchatter_story::markdown::read_arriving;
use wackchatter_story::memory::{self, Summary, Version};
use wackchatter_story::palette::{Choice, Treatment};
use wackchatter_story::preset::Effort;
use wackchatter_story::prompt::{Kind, PersonaPlace, Role};
use wackchatter_story::sketch::Sketch;
use wackchatter_story::snippets::Snippet;

use self::playing::Stands;
use crate::app::App;
use crate::arena::Screen;
use crate::characters::cuts;
use crate::chat::Part;
use crate::find::Area;
use crate::home;
use crate::margin::Tool;
use crate::menu::{ADD_WORD, GUESS};
use crate::personas::Page;
use crate::popup::{Pane, Popup};
use crate::settings::{Chapter, background_cut};

pub type Scene = (&'static str, fn(&mut App));

/// What is offered for a word that is misspelled.
fn misspelled() -> PopupMenu {
    let guesses = ["occasion", "occasions", "occasional"].into_iter().enumerate();
    PopupMenu::new()
        .items(guesses.map(|(n, guess)| PopupItem::new(format!("{GUESS}{n}"), guess)))
        .separator()
        .item(PopupItem::new(ADD_WORD, "Add to dictionary"))
        .separator()
        .items([("cut", "Cut"), ("copy", "Copy"), ("paste", "Paste")].map(|(id, name)| PopupItem::new(id, name)))
}

pub const SCENES: &[Scene] = &[
    ("chat", |app| app.show(read(sample::LAMP_ROOM, false))),
    ("unfolded", |app| {
        app.show(read(sample::LAMP_ROOM, false));
        let rows = app.view.chat.iter().flat_map(|chat| chat.rows.iter());
        app.unfolded = rows.filter(|row| row.reasoning.is_some()).map(|row| row.id.clone()).collect();
    }),
    ("menu", |app| {
        app.show(read(sample::LAMP_ROOM, false));
        app.show_message_menu("lamp-16", [640.0, 420.0]);
    }),
    ("menu in the list", |app| {
        app.margin.tool = Some(Tool::Characters);
        meet(app, sample::FORM);
        app.show_person_menu("Mira Vale.png", [200.0, 610.0]);
    }),
    ("menu at an older message", |app| {
        app.show(read(sample::LAMP_ROOM, false));
        app.show_message_menu("lamp-15", [640.0, 420.0]);
    }),
    ("menu at the bottom", |app| {
        app.show(read(sample::LAMP_ROOM, false));
        app.show_message_menu("lamp-16", [640.0, 700.0]);
    }),
    ("menu on a word", |app| {
        app.show(read(sample::LAMP_ROOM, false));
        app.menu.show([640.0, 420.0], misspelled());
    }),
    ("menu on a word at the bottom", |app| {
        app.show(read(sample::LAMP_ROOM, false));
        app.menu.show([640.0, 800.0], misspelled());
    }),
    ("misspelled", |app| {
        app.show(read(sample::LAMP_ROOM, false));
        app.line.begin("On ocasion {{char}} and Orsolya definately loose there way, but its *teh* lamp that maters.");
    }),
    ("chats", |app| {
        app.show(read(sample::LAMP_ROOM, false));
        app.popup = Some(Popup::Island(Pane::Cast));
    }),
    ("personas", |app| {
        app.show(read(sample::LAMP_ROOM, false));
        app.popup = Some(Popup::Island(Pane::Persona));
    }),
    ("search", |app| {
        app.show(read(sample::LAMP_ROOM, false));
        app.search(&mut Tx::default());
    }),
    ("blocked", |app| app.show(read(sample::LAMP_ROOM, false))),
    ("models", |app| {
        app.show(trading(read(sample::LAMP_ROOM, false)));
        app.choose_model(Job::Chat, &mut Tx::default());
    }),
    ("models found", |app| {
        app.show(trading(read(sample::LAMP_ROOM, false)));
        app.choose_model(Job::Chat, &mut Tx::default());
        app.look_for_model("opus");
    }),
    ("connections", |app| {
        app.margin.tool = Some(Tool::Settings);
        app.show(trading(read(sample::LAMP_ROOM, false)));
    }),
    ("connection", |app| {
        app.margin.tool = Some(Tool::Settings);
        app.show(trading(read(sample::LAMP_ROOM, false)));
        app.turn_connection("cloud");
    }),
    ("new connection", |app| {
        app.margin.tool = Some(Tool::Settings);
        app.show(trading(read(sample::LAMP_ROOM, false)));
        app.add_connection(&mut Tx::default());
    }),
    ("look", |app| looking(app, Effect::Fireflies)),
    ("rain", |app| looking(app, Effect::Rain)),
    ("leaves", |app| looking(app, Effect::Leaves)),
    ("finding", |app| {
        let find = Command::Find(Some("the lamp".into()));
        app.show(read_after(sample::LAMP_ROOM, false, [find]));
        app.find_words(Area::Chat, "the lamp");
    }),
    ("finding in the studio", |app| {
        crafting::section(app, Section::Definition);
        app.find_words(Area::Studio, "drawer");
    }),
    ("finding on a card", |app| {
        creating::show(app, Some(sessions::LETTERS));
        app.find_words(Area::Draft, "the");
    }),
    ("finding in a conversation", |app| {
        creating::show(app, Some(sessions::LETTERS));
        app.find_words(Area::Talk, "the");
    }),
    ("finding in a side chat", |app| {
        creating::show(app, Some(sessions::LETTERS));
        app.open_side(true, &mut Tx::default());
        app.find_words(Area::Side, "the");
    }),
    ("finding on the bench", |app| {
        creating::show(app, Some(sessions::EVENINGS));
        app.show_bench();
        app.find_words(Area::Bench, "the");
    }),
    ("finding in the arena", |app| {
        playing::blind(app, Stands::Decided);
        app.find_words(Area::Arena, "the");
    }),
    ("finding among the numbers", |app| {
        playing::screen(app, Screen::Board);
        app.find_words(Area::Arena, "how");
    }),
    ("finding in a preset session", |app| {
        creating::show(app, Some(sessions::EVENINGS));
        app.find_words(Area::Draft, "reply");
    }),
    ("finding in a preset", |app| {
        app.margin.tool = Some(Tool::Preset);
        app.show(read(sample::LAMP_ROOM, false));
        app.turn_prompt("custom-00000000-0000-4000-8000-000000000001");
        app.find_words(Area::Tool(Tool::Preset), "the");
    }),
    ("finding in a lorebook", |app| {
        shelved(app, sample::LAMP_ROOM, Some(Tome::Shelf(sample::CAUSEWAY.into())), Some(0));
        app.find_words(Area::Tool(Tool::Lorebooks), "the");
    }),
    ("finding in the settings", |app| {
        written(app, None);
        app.find_words(Area::Tool(Tool::Settings), "text");
    }),
    ("finding in instructions", |app| {
        creating::show(app, Some(sessions::LETTERS));
        app.popup = Some(Popup::Instructions);
        app.find_words(Area::Sheet, "card");
    }),
    ("held files", |app| {
        let offer = [
            (Parcel::Character, "Orsolya Reed"),
            (Parcel::Lorebook, "The causeway"),
            (Parcel::Picture, "harbour"),
            (Parcel::Unknown, "letter.txt"),
        ];
        let parcels = offer.map(|(kind, name)| (kind, name.to_owned())).to_vec();
        app.show(View { offer: Some(Offer { files: Vec::new(), parcels }.into()), ..read(sample::LAMP_ROOM, false) });
        app.drops.over = true;
    }),
    ("zoomed in", |app| {
        let mut view = read(sample::LAMP_ROOM, false);
        Arc::make_mut(&mut view.desk).zoom = 1.5;
        app.show(view);
    }),
    ("library settings", |app| kept(app, Some("/Volumes/Post/Stories"))),
    ("under the hood", |app| {
        app.margin.tool = Some(Tool::Settings);
        app.show(read(sample::LAMP_ROOM, false));
        app.open_chapter(Chapter::Hood, &mut Tx::default());
        app.unfold_hood();
    }),
    ("text settings", |app| written(app, None)),
    ("regex script", |app| written(app, Some("tags"))),
    ("preset", |app| {
        app.margin.tool = Some(Tool::Preset);
        app.show(read(sample::LAMP_ROOM, false));
    }),
    ("preset changed", |app| {
        app.margin.tool = Some(Tool::Preset);
        app.show(tuned(sample::LAMP_ROOM));
    }),
    ("prompt", |app| {
        app.margin.tool = Some(Tool::Preset);
        app.show(tuned(sample::LAMP_ROOM));
        app.turn_prompt("custom-1");
    }),
    ("marker", |app| {
        app.margin.tool = Some(Tool::Preset);
        app.show(read(sample::LAMP_ROOM, false));
        app.turn_prompt("chatHistory");
    }),
    ("memory", |app| {
        app.margin.tool = Some(Tool::Memory);
        app.show(recalling());
        app.unfold_memory(&[], true);
    }),
    ("memory settings", |app| {
        app.margin.tool = Some(Tool::Memory);
        app.show(recalling());
        app.unfold_memory(&["Rhythm", "How it writes", "Where it goes", "New chats"], false);
    }),
    ("summary prompt", |app| {
        app.margin.tool = Some(Tool::Memory);
        app.show(recalling());
        app.open_summary_prompt(&mut Tx::default());
    }),
    ("remembering", |app| {
        app.margin.tool = Some(Tool::Memory);
        let mut view = recalling();
        open(&mut view).remembering = Some(Remembering { done: 180, of: 600 });
        app.show(view);
    }),
    ("recap", |app| {
        app.show(retold(read(sample::LAMP_ROOM, false)));
        app.popup = Some(Popup::Island(Pane::Recap));
    }),
    ("characters", |app| {
        app.margin.tool = Some(Tool::Characters);
        meet(app, sample::FORM);
    }),
    ("character", |app| {
        app.margin.tool = Some(Tool::Characters);
        meet(app, sample::FORM);
        app.show_character(Some(ARCHIVIST.into()));
    }),
    ("card", |app| {
        meet(app, sample::FORM);
        app.margin.tool = Some(Tool::Card);
    }),
    ("card searched", |app| {
        meet(app, sample::FORM);
        app.margin.tool = Some(Tool::Card);
        app.look_for_in_card("the");
    }),
    ("card at a glance", |app| {
        meet(app, sample::FORM);
        app.popup = app.view.chat.as_ref().map(|chat| Popup::Glance(Arc::clone(&chat.rows[0].id)));
    }),
    ("creator notes", |app| {
        meet(app, sample::FORM);
        app.popup = app.view.chat.as_ref().map(|chat| Popup::Notes(Arc::clone(&chat.rows[0].id)));
    }),
    ("lorebooks", |app| {
        shelved(app, sample::LAMP_ROOM, None, None);
        app.unfold_lore(&["Scan settings"]);
    }),
    ("lorebook", |app| shelved(app, sample::LAMP_ROOM, Some(Tome::Shelf(sample::CAUSEWAY.into())), None)),
    ("lorebook in a card", |app| shelved(app, sample::FORM, Some(Tome::Card), None)),
    ("lore entry", |app| shelved(app, sample::LAMP_ROOM, Some(Tome::Shelf(sample::CAUSEWAY.into())), Some(0))),
    ("lore entry unfolded", |app| {
        shelved(app, sample::LAMP_ROOM, Some(Tome::Shelf(sample::CAUSEWAY.into())), Some(1));
        app.unfold_lore(&["Matching", "Chance and groups", "Recursion and budget"]);
    }),
    ("persona list", |app| {
        app.margin.tool = Some(Tool::Personas);
        app.show(read(sample::LONG, false));
    }),
    ("persona list with variants", |app| {
        app.margin.tool = Some(Tool::Personas);
        app.show(at_sea());
    }),
    ("new persona", |app| {
        app.margin.tool = Some(Tool::Personas);
        app.show(read(sample::LONG, false));
        app.popup = Some(Popup::NewPersona);
    }),
    ("persona", |app| {
        app.margin.tool = Some(Tool::Personas);
        app.show(read(sample::LONG, false));
        app.show_personas(Page::One("sam".into()));
    }),
    ("persona variant", |app| {
        app.margin.tool = Some(Tool::Personas);
        app.show(at_sea());
        app.show_personas(Page::One("sam-at-sea".into()));
    }),
    ("persona colours", |app| {
        app.margin.tool = Some(Tool::Personas);
        app.show(at_sea());
        app.show_personas(Page::One("sam-at-sea".into()));
        app.open_picker(1);
    }),
    ("persona from a card", |app| {
        app.margin.tool = Some(Tool::Personas);
        app.show(read(sample::LONG, false));
        app.begin_draft(&mut Tx::default());
    }),
    ("persona drafted", |app| {
        app.margin.tool = Some(Tool::Personas);
        app.show(read(sample::LONG, false));
        app.begin_draft(&mut Tx::default());
        app.draft_from(&"Mira Vale.png".into());
        for (number, words) in [(1, "Keeps a lighthouse. Late thirties, tall, wind-burned."), (2, DRAFTED)] {
            let drafted = Sketch { name: "Mira Vale".into(), description: words.into() };
            let sketch = Sketching { number, card: "Mira Vale.png".into(), came: Some(Ok(Arc::new(drafted))) };
            app.show(View { sketch: Some(Arc::new(sketch)), counted: 61, ..app.view.clone() });
        }
    }),
    ("persona being drafted", |app| {
        app.margin.tool = Some(Tool::Personas);
        app.show(read(sample::LONG, false));
        app.begin_draft(&mut Tx::default());
        app.draft_from(&"Mira Vale.png".into());
        let sketch = Sketching { number: 1, card: "Mira Vale.png".into(), came: None };
        app.show(View { sketch: Some(Arc::new(sketch)), ..app.view.clone() });
    }),
    ("home", |app| at_home(app, true)),
    ("home, pointing", |app| {
        at_home(app, true);
        app.home.point_at("Orsolya Reed.png");
    }),
    ("home, meeting", |app| {
        at_home(app, true);
        app.meet("Hester Quill.png");
    }),
    ("home without cards", |app| {
        at_home(app, true);
        let gone = ["Mira Vale.png", "Dagny Holt.png"];
        let mut view = app.view.clone();
        view.people = view.people.iter().filter(|one| !gone.contains(&&*one.card)).cloned().collect();
        app.show(view);
        app.home.point_at("Dagny Holt.png");
    }),
    ("home of a few", |app| at_home(app, false)),
    ("home beside characters", |app| {
        at_home(app, true);
        app.open_tool(Some(Tool::Characters), &mut Tx::default());
    }),
    ("all chats", |app| {
        at_home(app, true);
        app.search_chats(&mut Tx::default());
    }),
    ("sessions", |app| creating::show(app, None)),
    ("co-creator", |app| creating::show(app, Some(sessions::LETTERS))),
    ("co-creator, before", |app| {
        creating::show(app, Some(sessions::LETTERS));
        app.cocreator.show_before("description");
    }),
    ("co-creator writing", creating::writing),
    ("co-creator lore", |app| creating::show(app, Some(sessions::STREET))),
    ("co-creator, updates", creating::changelog),
    ("co-creator, instructions", |app| {
        creating::show(app, Some(sessions::LETTERS));
        app.open_instructions(&mut Tx::default());
    }),
    ("co-creator, save first", |app| {
        creating::show(app, Some(sessions::LETTERS));
        app.popup = Some(Popup::SaveFirst);
    }),
    ("sessions, instructions", |app| {
        creating::show(app, None);
        app.list_sessions(Some(Making::Card), &mut Tx::default());
        app.open_instructions(&mut Tx::default());
    }),
    ("co-creator, new card", |app| creating::show(app, Some(sessions::FERRYMAN))),
    ("co-creator, choosing", creating::clashing),
    ("co-creator, preset", |app| creating::show(app, Some(sessions::EVENINGS))),
    ("co-creator, bench", |app| {
        creating::show(app, Some(sessions::EVENINGS));
        app.show_bench();
    }),
    ("co-creator, giving", |app| {
        creating::show(app, Some(sessions::EVENINGS));
        app.show_bench();
        app.begin_giving("Better. But the second mug again?");
    }),
    ("co-creator, new test", |app| {
        creating::show(app, Some(sessions::EVENINGS));
        app.show_bench();
        app.plan_test(&mut Tx::default());
    }),
    ("studio", crafting::desk),
    ("studio, looking", |app| {
        crafting::desk(app);
        app.look_for_card("keep");
    }),
    ("studio, identity", |app| crafting::section(app, Section::Identity)),
    ("studio, definition", |app| crafting::section(app, Section::Definition)),
    ("studio, misspelled", crafting::misspelled),
    ("studio, greetings", |app| crafting::section(app, Section::Greetings)),
    ("studio, another greeting", crafting::greeting),
    ("studio, reading", crafting::reading),
    ("studio, examples", |app| crafting::section(app, Section::Examples)),
    ("studio, prompts", |app| crafting::section(app, Section::Prompts)),
    ("studio, lorebook", |app| crafting::section(app, Section::Lorebook)),
    ("studio, metadata", |app| crafting::section(app, Section::Metadata)),
    ("studio, changes", crafting::changes),
    ("studio, not saved", crafting::waiting),
    ("studio, save first", crafting::handing),
    ("studio, finding", crafting::finding),
    ("studio, settings", crafting::settings),
    ("arena", |app| playing::screen(app, Screen::Board)),
    ("arena, a round", playing::round),
    ("arena, one character", playing::only),
    ("arena, pool", playing::pool),
    ("arena, benchmark", |app| playing::screen(app, Screen::Bench)),
    ("arena, writing", |app| playing::blind(app, Stands::Writing)),
    ("arena, written", |app| playing::blind(app, Stands::Written)),
    ("arena, failed", |app| playing::blind(app, Stands::Failed)),
    ("arena, decided", |app| playing::blind(app, Stands::Decided)),
    ("arena, labelled", |app| playing::labelled(app, 0)),
    ("arena, side by side", |app| playing::labelled(app, 3)),
    ("arena, tournaments", |app| playing::screen(app, Screen::Cups)),
    ("arena, match", playing::fight),
    ("arena, new tournament", playing::plan),
    ("arena, setup", |app| playing::screen(app, Screen::Setup)),
    ("arena, empty", |app| playing::empty(app, Screen::Board)),
    ("arena, nothing to draw", |app| playing::empty(app, Screen::Bench)),
    ("arena, no tournaments", |app| playing::empty(app, Screen::Cups)),
    ("co-creator, which preset", |app| {
        creating::show(app, None);
        app.list_sessions(Some(Making::Preset), &mut Tx::default());
        app.popup = Some(Popup::WhichPreset);
    }),
    ("co-creator, which card", |app| {
        creating::show(app, None);
        app.list_sessions(Some(Making::Card), &mut Tx::default());
        app.popup = Some(Popup::WhichCard);
    }),
    ("co-creator, not written", |app| {
        creating::show(app, Some(sessions::FERRYMAN));
        app.popup = Some(Popup::Blank("first_mes"));
    }),
    ("co-creator, room", |app| {
        creating::show(app, Some(sessions::LETTERS));
        app.popup = Some(Popup::Island(Pane::Room));
    }),
    ("co-creator, others", |app| {
        creating::show(app, Some(sessions::LETTERS));
        app.popup = Some(Popup::Island(Pane::Sessions));
    }),
    ("co-creator, model", |app| {
        creating::show(app, Some(sessions::LETTERS));
        app.popup = Some(Popup::Island(Pane::Model(Job::Cocreator)));
    }),
    ("co-creator, search", |app| {
        creating::show(app, Some(sessions::LETTERS));
        app.search(&mut Tx::default());
    }),
    ("co-creator, side chat", |app| {
        creating::show(app, Some(sessions::LETTERS));
        app.open_side(true, &mut Tx::default());
    }),
    ("co-creator, examples", |app| {
        creating::show(app, Some(sessions::LETTERS));
        app.open_learn(&mut Tx::default());
    }),
    ("co-creator, sets", |app| {
        creating::show(app, Some(sessions::LETTERS));
        app.open_learn(&mut Tx::default());
        app.show_sets();
    }),
    ("co-creator, references", |app| {
        creating::show(app, Some(sessions::EVENINGS));
        app.open_learn(&mut Tx::default());
    }),
    ("co-creator, setup", |app| {
        creating::show(app, Some(sessions::LETTERS));
        app.open_setup(&mut Tx::default());
    }),
    ("co-creator, every session", |app| {
        creating::show(app, Some(sessions::LETTERS));
        app.open_setup(&mut Tx::default());
        app.show_every_session();
    }),
    ("co-creator, commands", |app| {
        creating::show(app, Some(sessions::LETTERS));
        app.open_sheet(Popup::CreatorCommands, &mut Tx::default());
    }),
    ("welcome", |app| app.show(nobody(Some(64), true))),
    ("welcome without anything", |app| app.show(nobody(None, false))),
    ("waiting", |app| app.show(arriving(Stage::Waiting))),
    ("thinking", |app| app.show(arriving(Stage::Thinking))),
    ("writing", |app| app.show(arriving(Stage::Writing))),
    ("others", |app| app.show(elsewhere(read(sample::LAMP_ROOM, false)))),
    ("others in the list", |app| {
        app.show(elsewhere(read(sample::LAMP_ROOM, false)));
        app.popup = Some(Popup::Island(Pane::Cast));
    }),
    ("lore", |app| {
        let mut view = elsewhere(arriving(Stage::Thinking));
        let live = open(&mut view).live.as_mut().map(Arc::make_mut).expect("a reply");
        live.lore = ["The thirteenth step", "Lamp oil", "The keeper's log", "Fog"].map(Into::into).into();
        app.show(view);
    }),
    ("editing", |app| {
        app.show(read(sample::LAMP_ROOM, false));
        for (message, part) in [("lamp-14", Part::Words), ("lamp-15", Part::Words), ("lamp-16", Part::Thoughts)] {
            app.edit(&message.into(), part, &mut Tx::default());
            app.unfolded.insert(message.into());
        }
    }),
    ("more", |app| {
        app.show(read(sample::LAMP_ROOM, false));
        app.popup = Some(Popup::More("lamp-16".into()));
        app.armed = Some("lamp-16".into());
    }),
    ("failed", |app| {
        let mut view = read(sample::LAMP_ROOM, false);
        let chat = open(&mut view);
        chat.rows = chat.rows[..chat.rows.len() - 1].into();
        chat.trouble = Some("OpenRouter took too long to answer (504). Try again in a moment.".into());
        chat.unsaved = Some("database or disk is full".into());
        app.show(view);
    }),
    ("line", |app| {
        compose(app, "*He sets the {{random::mug::lamp}} down.* \"Who else has a key? `4`, you said.\"", |_| ())
    }),
    ("line in two colours", |app| {
        let id = "sam-at-sea";
        let play = Command::Chat { chat: sample::LONG.into(), act: Act::PlayAs(Some(id.into())) };
        let colors = Choice {
            aura: Treatment::Gradient,
            speech: Treatment::Gradient,
            colors: Some(vec![[46.0, 125.0, 196.0], [224.0, 150.0, 76.0]]),
        };
        let recasts = [Recast::Vary("sam".into()), Recast::Color(colors)];
        let recasts = recasts.map(|what| Command::Persona { id: id.into(), what });
        let mut view = read_after(sample::LONG, false, recasts.into_iter().chain([play]));
        open(&mut view).blocked = None;
        app.show(view);
        app.line.begin("\"Then we go out tonight.\"");
    }),
    ("commands", |app| compose(app, "/r", |chat| chat.guides = Arc::default())),
    ("macros", |app| compose(app, "Good {{ti", |chat| chat.guides = Arc::default())),
    ("refused", |app| {
        compose(app, "/persona Bram", |_| ());
        app.line.refuse("No persona matches \"Bram\".");
    }),
    ("impersonating", |app| {
        compose(app, "He goes up.", |chat| {
            chat.live = Some(Arc::new(Live {
                number: 1,
                kind: Kind::Impersonate,
                row: None,
                draft: Some("*He takes the stairs two at a time.* \"Mira?".into()),
                marks: Arc::default(),
                stage: Stage::Writing,
                words: 9,
                whole: false,
                since: Instant::now(),
                again: None,
                lore: Arc::default(),
            }));
        });
    }),
    ("quick commands", |app| {
        compose(app, "", |_| ());
        app.open_sheet(Popup::Commands, &mut Tx::default());
    }),
    ("quick command editor", |app| {
        compose(app, "", |_| ());
        app.open_sheet(Popup::EditCommands, &mut Tx::default());
    }),
    ("guides", |app| {
        compose(app, "", |_| ());
        app.open_sheet(Popup::Guides, &mut Tx::default());
    }),
    ("guidance", |app| {
        compose(app, "", |chat| chat.guides = [chat.guides[0].clone()].into());
        app.open_sheet(Popup::Guides, &mut Tx::default());
        app.line.unfold_guidance(&app.view.desk);
    }),
    ("inspect", |app| look_back(app, |_| ())),
    ("ways to write", |app| {
        look_back(app, |_| ());
        let mut view = app.view.clone();
        open(&mut view).blocked = None;
        app.show(view);
        app.line.begin("*She holds the lamp up.*");
        app.popup = Some(Popup::Acts);
    }),
    ("inspect unfolded", |app| {
        look_back(app, |_| ());
        app.inspect.unfold(&[1, 7]);
    }),
    ("inspect raw", |app| {
        look_back(app, |_| ());
        app.inspect.show_raw(true);
    }),
    ("inspect writing", |app| {
        look_back(app, |inspection| {
            let mut turns = inspection.turns.to_vec();
            let last = turns.last_mut().and_then(|turn| turn.tries.last_mut()).expect("a reply");
            (last.outcome, last.total, last.trace, last.written) = (Outcome::Live, None, None, None);
            inspection.turns = turns.into();
        });
        let mut view = app.view.clone();
        open(&mut view).live = Some(Arc::new(Live {
            number: 1,
            kind: Kind::Send,
            row: None,
            draft: None,
            marks: Arc::default(),
            stage: Stage::Writing,
            words: 212,
            whole: false,
            since: Instant::now() - Duration::from_millis(7310),
            again: None,
            lore: Arc::default(),
        }));
        app.show(view);
    }),
    ("inspect an old one", |app| {
        look_back(app, |inspection| {
            inspection.turns = inspection.turns[..60].into();
            inspection.sheet = None;
        });
    }),
    ("ferry", |app| app.show(read(sample::FERRY_LOG, false))),
    ("long", |app| app.show(read(sample::LONG, false))),
    ("endless", |app| app.show(read(sample::ENDLESS, true))),
];

/// A chat somebody writes in, with this much written.
fn compose(app: &mut App, text: &str, change: fn(&mut Transcript)) {
    let snippet = |id: &str, name: &str, text: &str, on: bool| Snippet {
        id: id.into(),
        name: name.into(),
        text: text.into(),
        on,
    };
    let mut view = read(sample::LAMP_ROOM, false);
    let desk = Arc::make_mut(&mut view.desk);
    desk.commands = vec![
        snippet("1", "An ending", "Write an ending for this evening. Leave the lamp lit.", true),
        snippet("2", "", "[The weather turns. Say how it sounds from inside.]", true),
    ];
    let chat = open(&mut view);
    chat.blocked = None;
    chat.guides = [
        snippet("1", "Short replies", "Two paragraphs at most.", true),
        snippet("2", "Mira is tired", "{{char}} hasn't slept, and it shows in how she talks.", true),
        snippet("3", "Rain", "It is raining.", false),
    ]
    .into();
    change(chat);
    app.show(view);
    app.line.begin(text);
}

/// A long chat with Inspect beside it.
fn look_back(app: &mut App, change: fn(&mut Inspection)) {
    let mut view = read(sample::LONG, false);
    let inspection = view.inspection.as_mut().map(Arc::make_mut).expect("somebody looks");
    let last = inspection.at(&Look::Newest).map(|(_, one)| Arc::clone(&one.key)).expect("a reply");
    inspection.sheet = Some(Arc::new(sheet(last, view.chat.as_ref().expect("a chat"))));
    change(inspection);
    app.margin.tool = Some(Tool::Inspect);
    app.show(view);
}

/// What could have been sent for the last reply of this chat.
fn sheet(of: Arc<str>, chat: &Transcript) -> Sheet {
    let line = |who: &str, role: Role, text: &str| Line {
        who: who.into(),
        role,
        text: text.into(),
        preview: text.split_whitespace().take(18).collect::<Vec<_>>().join(" ").into(),
        tokens: text.len() / 4,
    };
    let block = |name: &str, source: Source, lines: Vec<Line>, mark: Option<Mark>| Block {
        name: name.into(),
        source,
        role: lines.iter().all(|line| line.role == lines[0].role).then(|| lines[0].role),
        history: source == Source::History,
        tokens: lines.iter().map(|line| line.tokens).sum(),
        lines,
        mark,
    };
    let system =
        |name: &str, source, text: &str, mark| block(name, source, vec![line("system", Role::System, text)], mark);
    let main = "Write the next reply as Orsolya Reed, and never for Sam.\n\nKeep to what she would see from the \
                wheelhouse. Two to five paragraphs. Let the crossing take as long as it takes.\n\n- Speech goes in \
                quotation marks.\n- What she does goes without them.\n- The bell stays missing.";
    let card = "Orsolya Reed runs the night ferry and keeps its log. She talks to it as if it answered.";
    let rows = chat.rows[..chat.rows.len() - 1].iter().map(|row| {
        let (who, role) = if row.yours { ("Sam", Role::User) } else { ("Orsolya Reed", Role::Assistant) };
        line(who, role, &row.text)
    });
    let mut earlier: Vec<Line> = rows.collect();
    let later = earlier.split_off(earlier.len() - 3);
    let blocks = vec![
        system("Main prompt", Source::Preset, main, None),
        system("Orsolya Reed · description", Source::Card, &card.repeat(18), None),
        system("Your persona · Sam", Source::You, "Sam came aboard with one bag and no ticket.", None),
        system(
            "Lore, before the card",
            Source::Lore,
            "The ferry has five buoys to pass. One of them is missing.",
            None,
        ),
        system(
            "Long evenings",
            Source::Preset,
            "Slow down. Nobody is in a hurry on a night crossing.",
            Some(Mark::New),
        ),
        block("Chat history", Source::History, earlier, None),
        system("Guides", Source::Preset, "Two paragraphs at most.", Some(Mark::Edited)),
        block("Chat history", Source::History, later, None),
    ];
    let change = |sign, text: &str| Change { sign, text: text.into() };
    let raw: Vec<_> = blocks.iter().flat_map(|block| &block.lines).map(|line| format!("    {:?}", line.text)).collect();
    Sheet {
        of,
        tokens: blocks.iter().map(|block| block.tokens).sum(),
        dropped: 14,
        over: None,
        changes: vec![
            change(Sign::Came, "lore · The missing buoy"),
            change(Sign::Went, "2 old messages no longer fit"),
            change(Sign::Came, "Long evenings"),
            change(Sign::Changed, "Guides edited"),
            change(Sign::Went, "Author’s note"),
        ],
        gone: vec![Gone { name: "Author’s note".into(), source: Source::Preset }],
        raw: format!("{{\n  \"model\": \"made/up\",\n  \"messages\": [\n{}\n  ]\n}}", raw.join(",\n")).into(),
        blocks,
    }
}

fn open(view: &mut View) -> &mut Transcript {
    Arc::make_mut(view.chat.as_mut().expect("a chat"))
}

const DRAFTED: &str = "Keeps the light at the end of the causeway and has for eleven years. Late thirties, tall, \
                       wind-burned, with a rope scar across the left palm.\n\nAnswers questions with questions.";

/// With somebody who has a variant, and colours that were picked.
fn at_sea() -> View {
    let id = "sam-at-sea";
    let colors = [[46.0, 125.0, 196.0], [224.0, 150.0, 76.0]];
    let colors = Choice { speech: Treatment::Gradient, colors: Some(colors.into()), ..Choice::default() };
    let recasts =
        [Recast::Vary("sam".into()), Recast::Color(colors), Recast::Place(PersonaPlace::Depth(2, Role::System))];
    read_after(sample::LONG, false, recasts.map(|what| Command::Persona { id: id.into(), what }))
}

/// Somebody with everything on their card that a card can have.
const ARCHIVIST: &str = "The Archivist.png";

/// With everybody in the library, their pictures, and what somebody thinks of them.
fn meet(app: &mut App, chat: &str) {
    let folder = |path: &str| Arrange::AddFolder(path.into());
    let rate = |card: &str, stars| Arrange::Rate { card: card.into(), stars: Some(stars) };
    let place = Arrange::Place { card: "Orsolya Reed.png".into(), folder: "Harbour/Night shift".into() };
    let all = [folder("Harbour"), folder("Harbour/Night shift"), folder("Empty shelf"), place];
    let all = all.into_iter().chain([rate("Mira Vale.png", 5), rate("Orsolya Reed.png", 3), rate(ARCHIVIST, 4)]);
    let all = all.map(Command::Characters).chain([Command::Study(Some(ARCHIVIST.into()))]);
    let (view, pictures) = read_with(chat, false, all, Shown::Tools);
    app.pictures = Some(pictures);
    app.show(view);
}

/// A long chat that was summed up three times, with somebody who looks at that.
fn recalling() -> View {
    let looks = [Command::Memory(true)];
    read_from(sample::LONG, false, |root| sum_up(root).expect("a chat to sum up"), looks, Shown::Nowhere).0
}

pub fn sum_up(root: &Path) -> wackchatter_library::Result<()> {
    const NOW: &str = "## Who’s who\n- **Orsolya Reed** runs the night ferry and trusts Sam with the ropes, not with \
        the wheel.\n- Sam comes aboard most nights. They *still* owe her a flask.\n\n## Where things stand\n- It is past \
        midnight on the crossing. The buoy is on the wrong side.\nThe bell has not rung since Tuesday.\n\n## What \
        happened\n- Sam missed the last boat and was let aboard anyway.\n- The old bell was taken down and put back.";
    let mut chats = Library::open(root)?.chats()?;
    let Some(mut chat) = chats.get(sample::LONG)? else { return Ok(()) };
    let last = NOW.rfind("\n- ").unwrap_or(NOW.len());
    let before =
        NOW[..last].replace("trusts Sam with the ropes, not with the wheel", "does not trust Sam with the ropes");
    // Two of them were changed since.
    let holds = |many: usize| {
        let all = chat.messages.iter().take(many).enumerate().filter(|(n, _)| !(300..302).contains(n));
        Some(all.map(|(_, message)| memory::print(message)).collect())
    };
    let hour = 60 * 60 * 1000;
    let now = jiff::Timestamp::now().as_millisecond();
    let version = |text: &str, many, ago: i64| Version {
        text: text.into(),
        holds: holds(many),
        until: None,
        written: Some(js::date(now - ago)),
    };
    let summary = Summary {
        now: version(NOW, 562, hour / 4),
        before: vec![version(&before, 482, 5 * hour), version(&before[..200], 402, 96 * hour)],
    };
    chat.metadata.insert("memoryMode".into(), "classic".into());
    chat.metadata.insert("summary".into(), summary.write());
    chats.save(&mut chat, &HashSet::new(), now)
}

/// With what happened so far told again.
fn retold(mut view: View) -> View {
    let text = "You came up the stairs late, with the rain still on you, and Mira did not ask why. The lamp was lit and \
                the gate was open, which it never is. There were two cups on the table.\n\nShe told you about the \
                keeper before her, and you let her think you had not heard it. Then the bell rang twice, and neither of \
                you had touched it.";
    let chat = view.chat.as_ref().expect("a chat");
    let recap = Recap {
        number: 1,
        chat: Arc::clone(&chat.chat),
        title: Arc::clone(&chat.title),
        model: Some("Claude Opus 5.6".into()),
        text: text.into(),
        dropped: 12,
        ended: Some(Ok(())),
    };
    view.recap = Some(Arc::new(recap));
    view
}

/// The settings about how it looks, with something that moves behind the chat.
fn looking(app: &mut App, effect: Effect) {
    let picks = Command::Set { place: "background".into(), value: "builtin:stormy-lighthouse".into() };
    app.margin.tool = Some(Tool::Settings);
    let picks = [picks, Command::Gallery(Hang::Pair(Some(effect)))];
    let (view, pictures) = read_with(sample::LAMP_ROOM, false, picks, Shown::Tools);
    app.pictures = Some(pictures);
    app.show(view);
    app.open_chapter(Chapter::Look, &mut Tx::default());
}

/// The library as somebody's could be, with a few chats in the bin and a folder to move it to.
fn kept(app: &mut App, folder: Option<&str>) {
    const DAY: i64 = 86_400_000;
    let now = jiff::Timestamp::now().as_millisecond();
    let mut view = read(sample::LAMP_ROOM, false);
    let binned = |title: &str, character: &str, messages, days| Binned {
        id: title.into(),
        title: title.into(),
        character: character.into(),
        messages,
        deleted: now - days * DAY,
    };
    let bin = [
        binned("Before the storm", "Mira Vale.png", 214, 0),
        binned("A quiet crossing", "Orsolya Reed.png", 38, 3),
        binned("Who keeps the keys", "The Warden.png", 9, 12),
    ];
    let usual = PathBuf::from("/Users/sam/Library/Application Support/WackChatter/Library");
    let verdict =
        |folder: &str| Verdict { path: folder.into(), spot: Spot::Free { same_disk: false }, warnings: Vec::new() };
    view.safe = Arc::new(Safe {
        root: usual.clone(),
        usual: Some(usual),
        size: Some((177_524_736, 412)),
        bin: Some(bin.into()),
        origin: Some(("/Users/sam/wackchatter/data".into(), now - 6 * DAY)),
        verdict: folder.map(|folder| Arc::new((folder.to_owned(), verdict(folder)))),
        ..Safe::default()
    });
    Arc::make_mut(&mut view.desk).backed_up = Some(now - 2 * DAY);
    app.margin.tool = Some(Tool::Settings);
    app.show(view);
    app.open_chapter(Chapter::Library, &mut Tx::default());
    app.name_folder(folder.unwrap_or_default());
}

/// The settings about text, with one of the scripts open.
fn written(app: &mut App, script: Option<&str>) {
    let hidden = Command::Set { place: "hiddenTags".into(), value: serde_json::json!(["lighthouse", "slow burn"]) };
    let sample = "<status>Wet through.</status> The door stands open.";
    let tried = script.map(|id| Command::Script(Amend::Try(Some((id.into(), sample.into())))));
    app.margin.tool = Some(Tool::Settings);
    let mut view = read_after(sample::LAMP_ROOM, false, [hidden].into_iter().chain(tried));
    let words = ["smol", "gloomwisp"].map(Into::into).into();
    let known = Vocabulary { words, learned: 12, made_up: 1140, ..Vocabulary::default() };
    view.vocabulary = Some(Arc::new(known));
    app.show(view);
    app.open_chapter(Chapter::Text, &mut Tx::default());
    if let Some(id) = script {
        app.turn_script(id);
        app.sample_script(sample);
    }
}

/// Somebody who reads the lorebooks, after a reply that drew on them.
fn shelved(app: &mut App, chat: &str, book: Option<Tome>, entry: Option<u64>) {
    let card = "Mira Vale.png";
    let gives = Command::Persona { id: "wren".into(), what: Recast::Book(Some(sample::CAUSEWAY.into())) };
    let put = |entry: u64, field: &'static str, value: serde_json::Value| Shelve::Put {
        book: Tome::Shelf(sample::CAUSEWAY.into()),
        entry,
        field,
        value,
    };
    let told = [
        put(1, "probability", 40.into()),
        put(1, "group", "The sea, the village".into()),
        Shelve::New,
        Shelve::Look(Some(Leaf { book, entry })),
    ];
    let mut view = read_after(chat, false, [gives].into_iter().chain(told.map(Command::Lore)));
    let which = |uid: u64, label: &str| Which {
        owner: Owner::Persona,
        book: sample::CAUSEWAY.into(),
        uid,
        label: label.into(),
    };
    let fired = |entry: Which, reason: Reason| Fired {
        entry,
        text: String::new(),
        tokens: 14,
        weight: 100.0,
        placement: Placement::Before,
        moved_from: None,
        reason,
        round: 0,
    };
    let said = Reason::Said { key: "causeway".into(), by: Some((0, "Wren".into(), true)) };
    let lore = Lore {
        fired: vec![fired(which(0, "The causeway"), said), fired(which(2, "What everyone knows"), Reason::Always)],
        skipped: vec![Skipped { entry: which(1, "Tide tables"), why: Why::Chance }],
        ..Lore::default()
    };
    open(&mut view).lore = Some(Arc::new(lore));
    let linked = view.people.iter().map(|person| {
        let mut person = Arc::clone(person);
        if *person.card == *card {
            Arc::make_mut(&mut Arc::make_mut(&mut person).facts).linked = Some(sample::CAUSEWAY.into());
        }
        person
    });
    view.people = linked.collect();
    app.margin.tool = Some(Tool::Lorebooks);
    app.show(view);
}

/// With a few things about the preset changed, and not saved.
fn tuned(chat: &str) -> View {
    let put = |place: &str, value: serde_json::Value| Tune::Put { place: place.into(), value };
    let content = "Write what {{char}} does and says, and leave {{user}} to {{user}}.\n\nThe weather is {{wether}}.";
    let tunes = [
        put("temperature", 0.85.into()),
        put("seed", 7.into()),
        Tune::Add { id: "custom-1".into(), notes: false },
        put("prompt/custom-1/name", "Whose words are whose".into()),
        put("prompt/custom-1/content", content.into()),
        put("prompt/custom-1/depth", 2.into()),
        put("prompt/custom-1/role", "user".into()),
        Tune::Move { prompt: "custom-1".into(), to: 3 },
        Tune::Add { id: "documentation-1".into(), notes: true },
        put("prompt/main/on", false.into()),
        Tune::Move { prompt: "jailbreak".into(), to: 1 },
    ];
    read_after(chat, false, tunes.map(Command::Preset))
}

/// The first of the favourites, as somebody picked it.
fn opus(market: &Market) -> Option<Picked> {
    market.favorites.first().map(|offer| Picked {
        pick: offer.pick.clone(),
        name: Arc::clone(&offer.name),
        connection: Some("OpenRouter".into()),
        levels: [Level::Low, Level::Medium, Level::High, Level::Xhigh, Level::Max].into(),
        own: Some(Own::At(Level::High)),
        preset: (Effort::Medium, Own::At(Level::Medium)),
        no_tools: false,
    })
}

/// With a few connections, and models on them.
fn trading(mut view: View) -> View {
    let market = market();
    Arc::make_mut(&mut view.desk).model = opus(&market);
    view.market = Arc::new(market);
    let chat = open(&mut view);
    chat.blocked = None;
    let share = |cached| Prompt { prompt: 8500, cached };
    chat.cached = Some(Cached { last: share(8200), lately: share(7735), replies: 10 });
    view
}

/// With something going on in other chats.
fn elsewhere(mut view: View) -> View {
    let state = |chat: &str| match chat {
        sample::FERRY_LOG => State::Writing,
        sample::LONG => State::Unread,
        _ => State::Quiet,
    };
    view.chats = view.chats.iter().map(|line| ChatLine { state: state(&line.chat.id), ..line.clone() }).collect();
    view
}

/// The last reply of a chat, while it is still being written.
fn arriving(stage: Stage) -> View {
    const THOUGHTS: &str = "The user has been asked whether it is polite. Mira would take the question seriously, \
         because she takes everything about the thing on the stairs seriously.\n\nShe has seen it wipe its feet. \
         That detail should come first, before anything frightening.\n\nThen the lamp. It is nearly out, and she \
         has noticed, and she won't say so until Wren does. I should keep her calm and a little amused, and let the";
    let mut view = read(sample::LAMP_ROOM, false);
    let chat = open(&mut view);
    let mut rows = chat.rows.to_vec();
    let last = rows.pop().expect("a message");
    chat.rows = rows.into();
    let end = last.text.char_indices().map(|(at, _)| at).take_while(|at| *at < 430).last().unwrap_or_default();
    let written = if stage == Stage::Writing { &last.text[..end] } else { "" };
    let thought = Reasoning {
        text: THOUGHTS.into(),
        source: THOUGHTS.into(),
        pieces: Arc::default(),
        words: THOUGHTS.split_whitespace().count(),
    };
    let row = Row {
        text: written.into(),
        source: written.into(),
        pieces: [read_arriving(written)].into(),
        reasoning: (stage != Stage::Waiting).then_some(thought),
        ..Row::clone(&last)
    };
    chat.live = Some(Arc::new(Live {
        number: 1,
        kind: Kind::Send,
        row: Some(Arc::new(row)),
        draft: None,
        marks: [1].into(),
        stage,
        words: if stage == Stage::Writing { written.split_whitespace().count() } else { 34 },
        whole: false,
        since: Instant::now(),
        again: None,
        lore: Arc::default(),
    }));
    view
}

/// A made-up library with this chat open, and everything about it ready.
/// Home, with a whole village or only with those who are in the library anyway.
fn at_home(app: &mut App, village: bool) {
    let more = |root: &Path| {
        if village {
            sample::village(root).expect("a village")
        }
    };
    let (mut view, pictures) = read_from(sample::LAMP_ROOM, false, more, [], Shown::Home);
    view.chat = None;
    // When somebody was last there, in hours, and what goes on.
    let since = [
        ("Mira Vale.png", 1, State::Quiet),
        ("Fenna Moor.png", 2, State::Writing),
        ("Orsolya Reed.png", 4 * 24 + 12, State::Quiet),
        ("Dagny Holt.png", 9 * 24, State::Unread),
        ("The Archivist.png", 11 * 24, State::Quiet),
        ("Bettina Crane.png", 16 * 24, State::Quiet),
        ("Emil and the dog.png", 33 * 24, State::Quiet),
        ("Corin Ash.png", 40 * 24, State::Quiet),
    ];
    let mut chats: Vec<ChatLine> = view.chats.to_vec();
    for (n, line) in chats.iter_mut().enumerate() {
        let Some((_, hours, state)) = since.iter().find(|(card, ..)| line.chat.character == *card) else { continue };
        line.state = *state;
        line.chat.modified = Timestamp::now().as_millisecond() - hours * 3_600_000 - n as i64;
        if line.chat.id != sample::LONG {
            line.chat.title = "New chat".into();
        }
    }
    chats.sort_by_key(|line| std::cmp::Reverse(line.chat.modified));
    view.chats = chats.into();
    app.pictures = Some(pictures);
    app.show(view);
}

/// A library nobody is in yet, beside one of 3.x with so many characters, and with a server on this computer.
fn nobody(older: Option<usize>, near: bool) -> View {
    let root = PathBuf::from("/Users/you/Library/Application Support/WackChatter/Library");
    let from_3x = older.map(|people| Older { root: "/Users/you/wackchatter/data".into(), holds: Some((people, 57)) });
    let server =
        |name: &str, running| Server { name: name.into(), address: "http://localhost:11434/v1".into(), running };
    let nearby = if near { vec![server("Ollama", Running::Yes(3))] } else { Vec::new() };
    View {
        library: wackchatter_engine::Library::Open(root.clone()),
        beginning: Some(Arc::new(Beginning { from_3x })),
        safe: Arc::new(Safe { root, ..Safe::default() }),
        market: Arc::new(Market { nearby, ..Market::default() }),
        ..View::default()
    }
}

fn read(chat: &str, endless: bool) -> View {
    read_after(chat, endless, [])
}

/// The same, once all of this was done.
fn read_after(chat: &str, endless: bool, before: impl IntoIterator<Item = Command>) -> View {
    read_with(chat, endless, before, Shown::Nowhere).0
}

/// Where the pictures on the cards are seen.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shown {
    Nowhere,
    Tools,
    Home,
}

/// The same, with the pictures on the cards.
fn read_with(
    chat: &str,
    endless: bool,
    before: impl IntoIterator<Item = Command>,
    portraits: Shown,
) -> (View, Arc<Pictures>) {
    read_from(chat, endless, |_| (), before, portraits)
}

/// The same, from a made-up library that something was done to.
fn fresh_folder() -> PathBuf {
    // Tests draw several at once.
    static SCENES: AtomicU32 = AtomicU32::new(0);
    let name = format!("wackchatter-scene-{}-{}", std::process::id(), SCENES.fetch_add(1, Ordering::Relaxed));
    let root = std::env::temp_dir().join(name);
    let _ = std::fs::remove_dir_all(&root);
    root
}

fn read_from(
    chat: &str,
    endless: bool,
    change: impl FnOnce(&Path),
    before: impl IntoIterator<Item = Command>,
    portraits: Shown,
) -> (View, Arc<Pictures>) {
    let root = fresh_folder();
    sample::write(&root, endless).expect("a made-up library");
    change(&root);
    let (wake, woken) = channel();
    let engine = Engine::start(Folders::default(), move || _ = wake.send(()));
    engine.send(Command::OpenLibrary(root.clone()));
    engine.send(Command::Inspect(Some(Look::Newest)));
    engine.send(Command::OpenChat(chat.into()));
    let before = before.into_iter().chain([Command::Preset(Tune::Weigh(true))]);
    let told = before.map(|command| engine.send(command)).last().unwrap_or_default();
    let (mut seen, mut view) = (0, View::default());
    while !(view.background.picture.is_some()
        && !view.background.comes
        && !view.chats.is_empty()
        && view.inspection.is_some()
        && view.heard >= told
        && view.bench.weight.as_ref().is_some_and(|weight| weight.chat)
        && view.vocabulary.is_some()
        && view.chat.as_ref().is_some_and(|open| *open.chat == *chat))
    {
        woken.recv_timeout(Duration::from_secs(30)).expect("the engine went quiet");
        if let Some(newer) = engine.newer(seen) {
            (seen, view) = newer;
        }
    }
    let pictures = Arc::clone(engine.pictures());
    let mut asked = 0;
    let mut cut = |path: &Path, changed: Option<i64>, cuts: Vec<Cut>| {
        let cuts: HashSet<Cut> = cuts.into_iter().collect();
        asked += cuts.len() as u64;
        cuts.into_iter().for_each(|cut| _ = pictures.get(path, changed, cut));
        // Only so many wait at once, and the rest are forgotten.
        while pictures.made() < asked {
            woken.recv_timeout(Duration::from_secs(30)).expect("the pictures never came");
        }
    };
    for person in view.people.iter() {
        let cuts = match portraits {
            Shown::Nowhere => Vec::new(),
            Shown::Tools => cuts(person).collect(),
            Shown::Home => home::cuts(person, view.people.len()),
        };
        cut(&person.facts.path, person.facts.modified, cuts);
    }
    for hung in view.gallery.pictures.iter().filter(|_| portraits == Shown::Tools) {
        cut(&hung.path, hung.changed, vec![background_cut()]);
    }
    // It writes down what it still has to on its way out.
    drop(engine);
    let _ = std::fs::remove_dir_all(&root);
    (view, pictures)
}
