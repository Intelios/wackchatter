//! What 3.3's answers don't hold: the rules themselves, in words.

use super::bracket::{Bracket, Match, Stage, Tournament, points, stage_name};
use super::merges::Merges;
use super::ratings::{Replay, START};
use super::*;

fn side(contender: &str) -> Side {
    Side {
        contender: contender.into(),
        model: format!("{contender}'s model").into(),
        provider: "openrouter".into(),
        text: "Yes.".into(),
        usage: None,
    }
}

fn rounds(all: &[(&str, &str, Verdict)]) -> Vec<Arc<Round>> {
    let round = |(at, (left, right, verdict)): (usize, &(&str, &str, Verdict))| {
        Arc::new(Round {
            id: at.to_string().into(),
            created: at as i64,
            card: "ada.png".into(),
            cue: "Hi.".into(),
            left: side(left),
            right: side(right),
            verdict: *verdict,
        })
    };
    all.iter().enumerate().map(round).collect()
}

#[test]
fn a_win_moves_both_a_tie_lifts_both_and_a_round_thrown_out_moves_nothing() {
    let ratings = |verdict| {
        let replay = Replay::new(&rounds(&[("a", "b", verdict)]), &[]);
        ["a", "b"].map(|id| replay.row(id).unwrap().rating - START)
    };
    assert_eq!(ratings(Verdict::Left), [16, -16]);
    assert_eq!(ratings(Verdict::Right), [-16, 16]);
    assert_eq!(ratings(Verdict::Tie), [1, 1]);
    assert_eq!(ratings(Verdict::Bad), [0, 0]);
}

#[test]
fn a_preview_says_what_the_round_then_does() {
    let mut all = vec![("a", "b", Verdict::Left), ("c", "a", Verdict::Tie), ("a", "c", Verdict::Left)];
    let before = Replay::new(&rounds(&all), &[]);
    for verdict in Verdict::ALL {
        let (a, d) = before.preview("a", "d", verdict);
        all.push(("a", "d", verdict));
        let after = Replay::new(&rounds(&all), &[]);
        assert_eq!([a.after, d.after], ["a", "d"].map(|id| after.row(id).unwrap().rating));
        assert_eq!([a.before, d.before], [before.row("a").unwrap().rating, START]);
        all.pop();
    }
}

#[test]
fn taking_a_merge_back_leaves_no_trace() {
    let all = rounds(&[("a", "b", Verdict::Left), ("a2", "b", Verdict::Left), ("a", "a2", Verdict::Right)]);
    let (merged, gone) = Merges::new([("a2", "a")]).view(&all);
    assert_eq!((merged.len(), gone), (2, 1), "a model says nothing by meeting itself");
    assert_eq!(Replay::new(&merged, &[]).row("a").unwrap().record.wins, 2);
    assert_eq!(Merges::default().view(&all), (all.clone(), 0));
    // Somebody's own editing can lead round in a circle.
    let circle = Merges::new([("a", "b"), ("b", "c"), ("c", "a"), ("z", "b")]);
    assert_eq!(["a", "b", "c", "z"].map(|id| circle.of(id)), ["a"; 4]);
}

#[test]
fn whoever_wins_goes_on_and_the_final_counts_most() {
    let stage = Stage { card: "ada.png".into(), cue: "Hi.".into() };
    let mut cup = Tournament {
        id: "cup".into(),
        created: 0,
        name: "Cup".into(),
        abandoned: false,
        size: 4,
        entrants: ["a", "b", "c", "d"].map(Into::into).to_vec(),
        stages: vec![stage.clone(), stage],
        matches: Vec::new(),
    };
    let play = |cup: &mut Tournament, left_won| {
        let bracket = Bracket::of(cup);
        let slot = bracket.next().unwrap();
        let (left, right) = slot.ready().unwrap();
        let one = Match {
            id: "".into(),
            created: cup.matches.len() as i64,
            stage: slot.stage,
            place: slot.place,
            card: "ada.png".into(),
            cue: "Hi.".into(),
            left: side(left),
            right: side(right),
            left_won,
            again: false,
        };
        cup.matches.push(one);
    };
    [true, false].into_iter().for_each(|won| play(&mut cup, won));
    let final_ = Bracket::of(&cup).next().cloned().unwrap();
    assert_eq!(final_.ready().map(|(a, d)| (&**a, &**d)), Some(("a", "d")));
    play(&mut cup, false);
    let bracket = Bracket::of(&cup);
    assert_eq!((bracket.champion().map(|id| &**id), bracket.next(), bracket.progress()), (Some("d"), None, (3, 3)));
    let ladder = ladder::ladder(&[cup], &["e".into()]);
    let rungs: Vec<_> = ladder.iter().map(|rung| (&*rung.contender, rung.points, rung.titles.len())).collect();
    assert_eq!(rungs, [("d", 3, 1), ("a", 1, 0), ("b", 0, 0), ("c", 0, 0), ("e", 0, 0)]);
    assert_eq!([0, 1, 2, 3].map(points), [1, 2, 4, 8]);
    assert_eq!([0, 1, 2, 3].map(|at| stage_name(16, at)), ["Round of 16", "Quarter-finals", "Semi-finals", "Final"]);
}
