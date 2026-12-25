use wackchatter_story::arena::bracket::Bracket;

use super::*;
use crate::{Library, sample};

const NOW: i64 = 1_791_500_000_000;

fn room() -> (tempfile::TempDir, Library) {
    let folder = tempfile::tempdir().unwrap();
    let library = sample::write(&folder.path().join("library"), false).unwrap();
    (folder, library)
}

#[test]
fn rounds_come_back_as_they_were_and_go_with_all_they_have() {
    let (_folder, library) = room();
    let mut chats = library.chats().unwrap();
    assert!(chats.arena().unwrap().rounds().unwrap().is_empty(), "a library that was made here has none");
    let side = |id: &str, usage| Side {
        contender: id.into(),
        model: "maker/m".into(),
        provider: "openrouter".into(),
        text: "\"Hm.\"\n".into(),
        usage,
    };
    let usage = Usage { connection: "c".into(), read: Some(900), written: None, took: Some(1200), began: Some(80) };
    let round = |id: &str, left: &str, right: &str, created, verdict| Round {
        id: id.into(),
        created,
        card: "ada.png".into(),
        cue: "*waves*".into(),
        left: side(left, Some(usage.clone())),
        right: side(right, None),
        verdict,
    };
    let all = [
        round("1", "a", "b", 10, Verdict::Left),
        round("2", "c", "a", 5, Verdict::Bad),
        round("3", "b", "c", 10, Verdict::Tie),
    ];
    let mut arena = chats.arena().unwrap();
    all.iter().for_each(|round| arena.add_round(round).unwrap());
    let back: Vec<Round> = arena.rounds().unwrap().iter().map(|round| Round::clone(round)).collect();
    assert_eq!(back, [all[1].clone(), all[0].clone(), all[2].clone()], "the first one played first");

    arena.follow("ada.png", "Ada.png").unwrap();
    assert!(arena.rounds().unwrap().iter().all(|round| *round.card == *"Ada.png"));
    assert_eq!(arena.remove_contender("a").unwrap(), 2);
    assert_eq!(arena.clear_rounds().unwrap(), 1);
    let left: i64 = arena.0.query_row("SELECT count(*) FROM arena_round_usage", [], |row| row.get(0)).unwrap();
    assert_eq!(left, 0, "what they used went along");
}

#[test]
fn a_place_in_a_tournament_is_only_played_once() {
    let (_folder, library) = room();
    sample::arena(&library, NOW).unwrap();
    let mut chats = library.chats().unwrap();
    let mut arena = chats.arena().unwrap();
    let cups = arena.tournaments().unwrap();
    let names: Vec<_> = cups.iter().map(|cup| (&*cup.name, cup.matches.len(), cup.abandoned)).collect();
    assert_eq!(names, [("The harbour cup", 3, false), ("After the storm", 1, false)]);
    assert!(Bracket::of(&cups[0]).champion().is_some() && Bracket::of(&cups[1]).champion().is_none());
    let again = Match { id: "again".into(), ..cups[1].matches[0].clone() };
    assert!(matches!(arena.add_match(&cups[1].id, &again), Err(Error::Played)));

    arena.set_tournament(&cups[1].id, "Before it", true).unwrap();
    // A card that is called something else has to be found when its stage comes up.
    let card = Arc::clone(&cups[1].stages[1].card);
    arena.follow(&card, "Else.png").unwrap();
    let cup = arena.tournaments().unwrap().remove(1);
    assert_eq!((&*cup.name, cup.abandoned, &*cup.stages[1].card), ("Before it", true, "Else.png"));
    arena.remove_tournament(&cups[0].id).unwrap();
    assert_eq!(arena.tournaments().unwrap().len(), 1);
    let left: i64 = arena.0.query_row("SELECT count(*) FROM arena_matches", [], |row| row.get(0)).unwrap();
    assert_eq!(left, 1, "its matches went along");
}
