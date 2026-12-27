//! Connections and models, from what a server says it has to the reply one of them writes.

mod common;

use std::sync::Arc;

use common::{Asked, Desk, KEY};
use serde_json::{Value, json};
use wackchatter_engine::model::Own;
use wackchatter_engine::models::{Market, Price, Running, Source};
use wackchatter_engine::{Act, Change, Choose, Command, View};
use wackchatter_library::{Connection, Job, Key, Kind, Library, Pick, Thinks, sample};
use wackchatter_story::preset::Effort;
use wackcore::catalog::Level;

const UP: &str = "made/up";

fn choose(desk: &Desk, choose: Choose) {
    desk.window.engine.send(Command::Models(choose));
}

fn change(desk: &Desk, id: &str, change: Change) {
    desk.window.engine.send(Command::Connection { id: id.into(), change });
}

fn source(view: &View, id: &str) -> Option<Arc<Source>> {
    view.market.connections.iter().find(|source| source.connection.id == id).cloned()
}

fn until_source(desk: &mut Desk, id: &str, ready: impl Fn(&Source) -> bool) -> Arc<Source> {
    let view = desk.window.until(|view| source(view, id).is_some_and(|source| ready(&source)));
    source(view, id).unwrap()
}

fn until_market(desk: &mut Desk, ready: impl Fn(&Market) -> bool) -> Arc<Market> {
    Arc::clone(&desk.window.until(|view| ready(&view.market)).market)
}

fn names(source: &Source) -> Vec<String> {
    source.offers.iter().flat_map(|offers| offers.iter()).map(|offer| offer.name.to_string()).collect()
}

fn list(ids: &[&str]) -> Value {
    json!({ "data": ids.iter().map(|id| json!({ "id": id })).collect::<Vec<_>>() })
}

fn asks_for_a_list(asked: &Asked) -> bool {
    asked.head.starts_with("GET /v1/models ")
}

#[test]
fn a_connection_is_asked_once_what_it_has() {
    let mut desk = Desk::new(sample::LAMP_ROOM, &json!({}));
    let here = until_source(&mut desk, "here", |_| true);
    assert_eq!((here.key.as_deref(), here.needs_key), (Some("this"), false));
    assert_eq!(
        (&*here.jobs, here.asking, here.offers.is_none()),
        (&[Job::Chat, Job::Summary, Job::Cocreator, Job::Bench][..], false, true)
    );
    assert!(desk.provider.is_idle(), "nobody asks before somebody wants to know");

    choose(&desk, Choose::Look { again: false });
    let asked = desk.provider.asked();
    assert!(asks_for_a_list(&asked) && asked.head.contains(KEY), "{}", asked.head);
    assert!(until_source(&mut desk, "here", |here| here.asking).offers.is_none());
    asked.give(&json!({ "data": [{ "id": UP, "name": "Up", "context_length": 9000 }, { "id": "claude-opus-5-6" }] }));
    let here = until_source(&mut desk, "here", |here| !here.asking);
    assert_eq!(names(&here), ["Up", "Claude Opus 5.6"]);
    let offers = here.offers.as_ref().unwrap();
    assert_eq!((offers[0].context, offers[1].context, offers[1].price), (Some(9000), Some(1_000_000), Price::Unknown));
    assert!(here.took.is_some() && here.failed.is_none());

    choose(&desk, Choose::Look { again: false });
    assert!(desk.provider.is_idle(), "it has said so");
    desk.restart(sample::LAMP_ROOM);
    let here = until_source(&mut desk, "here", |here| here.offers.is_some());
    assert_eq!((names(&here).len(), here.took), (2, None), "what it said is still known");
    choose(&desk, Choose::Look { again: false });
    desk.provider.asked().give(&list(&["other"]));
    assert_eq!(names(&until_source(&mut desk, "here", |here| here.took.is_some())), ["other"]);
}

#[test]
fn a_server_that_wont_say_is_asked_again() {
    let mut desk = Desk::new(sample::LAMP_ROOM, &json!({}));
    choose(&desk, Choose::Look { again: false });
    desk.provider.asked().refuse("401 Unauthorized", &format!("{KEY} is no good"));
    let here = until_source(&mut desk, "here", |here| here.failed.is_some());
    let why = here.failed.as_deref().unwrap();
    assert!(why.contains("did not accept the API key") && !why.contains(KEY), "{why}");
    choose(&desk, Choose::Look { again: false });
    desk.provider.asked().give(&json!({ "data": [] }));
    let here = until_source(&mut desk, "here", |here| !here.asking && here.failed.as_deref() != Some(why));
    assert_eq!(here.failed.as_deref(), Some("127.0.0.1 listed no models."));
    change(&desk, "here", Change::Test);
    desk.provider.asked().give(&list(&[UP]));
    assert_eq!(until_source(&mut desk, "here", |here| here.took.is_some()).failed, None);
}

#[test]
fn a_model_is_picked_and_answers() {
    let mut desk = Desk::new(sample::LAMP_ROOM, &json!({ "models": {} }));
    let chat = desk.window.until_chat(|chat| chat.blocked.is_some());
    assert_eq!(chat.blocked.as_deref(), Some("Choose a chat model to start writing."));
    let pick = Pick::new("here", "claude-opus-5-6");
    choose(&desk, Choose::Pick { job: Job::Chat, pick: Some(pick.clone()) });
    desk.window.until_chat(|chat| chat.blocked.is_none());
    let view = desk.window.until(|view| view.market.recent.len() == 1);
    let picked = view.desk.model.clone().unwrap();
    assert_eq!((&picked.pick, &*picked.name, picked.connection.as_deref()), (&pick, "Claude Opus 5.6", Some("Here")));
    assert_eq!((picked.levels.first(), picked.levels.last(), picked.own), (Some(&Level::Low), Some(&Level::Max), None));
    // "Auto" says nothing, whichever model it is for.
    assert_eq!(picked.preset, (Effort::Auto, Own::Auto));

    let mut say = |own: Option<Own>| {
        choose(&desk, Choose::Think { at: Thinks::Chat, pick: pick.clone(), own });
        desk.window.until(|view| view.desk.model.as_ref().is_some_and(|model| model.own == own));
        desk.window.act(Act::Say("Hello".into()));
        let mut asked = desk.provider.asked();
        let body = asked.body.clone();
        desk.window.until_chat(|chat| chat.live.is_some());
        asked.say("Hm.");
        asked.end("stop");
        desk.window.until_chat(|chat| chat.live.is_none());
        body
    };
    let body = say(Some(Own::At(Level::Xhigh)));
    assert_eq!((&body["model"], &body["reasoning_effort"]), (&json!("claude-opus-5-6"), &json!("xhigh")));
    assert_eq!(say(Some(Own::Auto)).get("reasoning_effort"), None);
    let preset = say(None);
    assert!(preset.get("reasoning_effort") != Some(&json!("xhigh")), "the preset says it again");
    // 900 of the 1,000 tokens of each of the three came from the cache.
    let cached = desk.window.until_chat(|chat| chat.cached.is_some_and(|cached| cached.replies == 3)).cached.unwrap();
    assert_eq!((cached.last.percent(), cached.lately.prompt, cached.lately.cached), (90, 3000, 2700));

    choose(&desk, Choose::Star { pick: pick.clone(), starred: true });
    choose(&desk, Choose::Fold { group: "recent".into(), open: false });
    let market = until_market(&mut desk, |market| !market.folds.is_empty());
    assert_eq!((&market.favorites[0].pick, market.folds.get("recent")), (&pick, Some(&false)));
    desk.restart(sample::LAMP_ROOM);
    let market = until_market(&mut desk, |market| !market.favorites.is_empty());
    assert_eq!((&market.recent[0].pick, market.folds.get("recent")), (&pick, Some(&false)));
}

#[test]
fn a_connection_is_made_moved_and_removed() {
    let mut desk = Desk::new(sample::LAMP_ROOM, &json!({}));
    let address = desk.provider.address.clone();
    let new =
        Connection { name: "Here".into(), address: address.clone(), shows_thinking: true, ..Connection::default() };
    let held = |desk: &Desk| Library::open(desk.root()).unwrap().key("new").unwrap().map(|key| key.reveal().to_owned());
    change(&desk, "new", Change::Put(new.clone()));
    change(&desk, "new", Change::Key(Key::new("sk-another-key-0123")));
    change(&desk, "new", Change::Test);
    let asked = desk.provider.asked();
    assert!(asked.head.contains("sk-another-key-0123"));
    asked.give(&list(&[UP]));
    let made = until_source(&mut desk, "new", |new| new.took.is_some());
    assert_eq!((&*made.connection.name, made.key.as_deref()), ("Here 2", Some("0123")), "a name nobody has");
    assert_eq!(held(&desk).as_deref(), Some("sk-another-key-0123"));
    assert_eq!(desk.settings()["connections"][1]["name"], "Here 2");
    assert!(!desk.settings().to_string().contains("sk-another"), "a key is only in one place");

    // Another name for the same server changes nothing about it.
    change(
        &desk,
        "new",
        Change::Put(Connection { name: "Mine".into(), address: format!("{address}/"), ..new.clone() }),
    );
    let made = until_source(&mut desk, "new", |new| new.connection.name == "Mine");
    assert_eq!((made.key.as_deref(), names(&made)), (Some("0123"), vec![UP.to_owned()]));
    // Another server is another matter.
    change(&desk, "new", Change::Put(Connection { kind: Kind::Anthropic, ..made.connection.clone() }));
    let made = until_source(&mut desk, "new", |new| new.connection.kind == Kind::Anthropic);
    assert_eq!((made.key.as_deref(), names(&made), held(&desk)), (None, Vec::new(), None));

    choose(&desk, Choose::Pick { job: Job::Chat, pick: Some(Pick::new("new", UP)) });
    until_source(&mut desk, "new", |new| new.jobs.contains(&Job::Chat));
    change(&desk, "new", Change::Key(Key::new("sk-another-key-4567")));
    until_source(&mut desk, "new", |new| new.key.as_deref() == Some("4567"));
    change(&desk, "new", Change::Remove);
    let market = until_market(&mut desk, |market| market.connections.len() == 1);
    assert!(market.recent.is_empty());
    desk.window.until_chat(|chat| chat.blocked.is_some());
    assert_eq!(held(&desk), None, "a key without a connection can only leak");
    assert_eq!(desk.settings()["models"]["chat"], Value::Null);
    let keys = std::fs::read_to_string(desk.root().join("secrets.json")).unwrap();
    assert!(keys.contains(KEY) && !keys.contains("sk-another"));
}

#[test]
fn a_connection_that_is_gone_is_not_given_a_key() {
    let mut desk = Desk::new(sample::LAMP_ROOM, &json!({}));
    change(&desk, "gone", Change::Key(Key::new("sk-nobody-needs-this")));
    change(&desk, "here", Change::Test);
    desk.provider.asked().give(&list(&[UP]));
    until_source(&mut desk, "here", |here| here.took.is_some());
    assert!(!std::fs::read_to_string(desk.root().join("secrets.json")).unwrap().contains("nobody-needs"));
}

#[test]
fn a_server_on_this_computer_is_found() {
    let mut desk = Desk::new(sample::LAMP_ROOM, &json!({}));
    let running = |market: &Market, wanted| market.nearby.first().is_some_and(|server| server.running == wanted);
    choose(&desk, Choose::LookAround);
    let asked = desk.provider.asked();
    assert!(asks_for_a_list(&asked) && !asked.head.to_lowercase().contains("authorization"), "{}", asked.head);
    asked.give(&list(&["a", "b"]));
    let market = until_market(&mut desk, |market| running(market, Running::Yes(2)));
    assert_eq!((&*market.nearby[0].name, &*market.nearby[0].address), ("Next door", &*desk.provider.address));
    choose(&desk, Choose::LookAround);
    desk.provider.asked().give(&json!({ "object": "list", "data": null }));
    until_market(&mut desk, |market| running(market, Running::Yes(0)));
    choose(&desk, Choose::LookAround);
    desk.provider.asked().refuse("404 Not Found", "Somebody's web page");
    until_market(&mut desk, |market| running(market, Running::No));
}

/// What is known about models comes from elsewhere, and only when somebody asks for all of it again.
#[test]
fn what_is_known_is_fetched_when_asked_for() {
    let mut desk = Desk::new(sample::LAMP_ROOM, &json!({}));
    let both = |desk: &Desk| {
        let mut asked = [desk.provider.asked(), desk.provider.asked()];
        asked.sort_by_key(|asked| !asks_for_a_list(asked));
        asked
    };
    choose(&desk, Choose::Look { again: true });
    let [models, almanac] = both(&desk);
    assert!(!almanac.head.contains(KEY) && almanac.head.starts_with("GET /v1 "), "{}", almanac.head);
    models.give(&list(&[UP]));
    assert_eq!(names(&until_source(&mut desk, "here", |here| here.took.is_some())), [UP]);
    let vendor = json!({ "name": "Next Door", "api": desk.provider.address, "models": {
        "made/up": { "name": "Upwards", "tool_call": true, "cost": { "input": 1, "output": 2 } }
    } });
    almanac.give(&json!({ "providers": { "next-door": vendor }, "models": {} }));
    let here = until_source(&mut desk, "here", |here| names(here) != [UP]);
    assert_eq!(names(&here), ["Upwards"]);
    let market = until_market(&mut desk, |market| !market.learning);
    assert_eq!((market.ignorant.as_deref(), &*market.vendors[0].name), (None, "Next Door"));

    // It is still known the next time, and a failure leaves it that way.
    desk.restart(sample::LAMP_ROOM);
    assert_eq!(names(&until_source(&mut desk, "here", |here| here.offers.is_some())), ["Upwards"]);
    choose(&desk, Choose::Look { again: true });
    let [models, almanac] = both(&desk);
    models.give(&list(&[UP]));
    almanac.refuse("503 Service Unavailable", "");
    let market = until_market(&mut desk, |market| market.ignorant.is_some());
    assert_eq!(market.ignorant.as_deref(), Some("models.dev answered with HTTP 503."));
    assert_eq!(names(&until_source(&mut desk, "here", |here| here.took.is_some())), ["Upwards"]);
}

/// A server that says how much it holds is believed.
#[test]
fn a_prompt_is_made_to_fit_what_the_server_holds() {
    let mut desk = Desk::new(sample::LONG, &json!({}));
    let sent = |desk: &mut Desk| {
        desk.window.act(Act::Say("Hello".into()));
        let asked = desk.provider.asked();
        let sent = asked.body["messages"].as_array().unwrap().len();
        desk.window.until_chat(|chat| chat.live.is_some());
        asked.end("stop");
        desk.window.until_chat(|chat| chat.live.is_none());
        sent
    };
    let all = sent(&mut desk);
    choose(&desk, Choose::Look { again: false });
    desk.provider.asked().give(&json!({ "data": [{ "id": UP, "max_model_len": 4096 }] }));
    until_source(&mut desk, "here", |here| here.took.is_some());
    let fitting = sent(&mut desk);
    assert!(fitting < all / 4, "{fitting} of {all}");
}
