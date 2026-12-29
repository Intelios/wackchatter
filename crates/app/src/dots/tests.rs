//! Every scene against 3.3's: `tools/answers/run.ts` asked it for a few moments of each.

use std::path::PathBuf;

use serde_json::Value;

use super::*;

fn answers(name: &str) -> Vec<Value> {
    let kept = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/answers");
    let folder = std::env::var_os("ANSWERS").map_or(kept, PathBuf::from);
    serde_json::from_slice(&std::fs::read(folder.join(format!("{name}.json"))).unwrap()).unwrap()
}

/// The tool's own numbers, which start again for each question.
fn chance(seed: &Value) -> impl FnMut() -> f64 {
    let mut state = seed.as_u64().unwrap() as u32;
    move || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(state) / f64::from(2.0f32.powi(32))
    }
}

/// How many shapes there are, and their numbers added up, each counted as often as its place.
fn sums(frame: Frame) -> Vec<f64> {
    let mut sums = vec![0.0; 8];
    for (i, shape) in frame.shapes().enumerate() {
        let numbers = match shape {
            Shape::Disc { hero, body: Body { x, y, rx, ry, rot, flash } } => {
                [if hero { 1.0 } else { 2.0 }, x, y, rx, ry, rot, flash]
            }
            Shape::Arc { x, y, radius, width, from, sweep } => [3.0, x, y, radius, width, from, sweep],
            Shape::Rays { x, y, from, length, count, turn } => [4.0, x, y, from, length, count as f64, turn],
        };
        sums[0] += 1.0;
        for (sum, number) in sums[1..].iter_mut().zip(numbers) {
            *sum += (i + 1) as f64 * number;
        }
    }
    sums
}

#[test]
fn every_scene_moves_as_it_did() {
    let asked = answers("dots");
    for question in &asked {
        let name = question["scene"].as_str().unwrap();
        let stage = Stage::new(question["width"].as_f64().unwrap());
        let scene = SCENES.iter().find(|scene| scene.name == name).unwrap();
        let play = (scene.start)(&mut chance(&question["seed"]), &stage);
        for moment in question["moments"].as_array().unwrap() {
            let t = moment["t"].as_f64().unwrap();
            let mut frame = Frame::rest(&stage);
            play(t, &stage, &mut frame);
            let expected: Vec<f64> = serde_json::from_value(moment["sums"].clone()).unwrap();
            let same = |(ours, theirs): (&f64, &f64)| (ours - theirs).abs() < 1e-4;
            let ours = sums(frame);
            assert!(ours.iter().zip(&expected).all(same), "{name} at {t}\n  ours {ours:?}\ntheirs {expected:?}");
        }
    }
    let seen = |scene: &Scene| asked.iter().any(|question| question["scene"] == scene.name);
    assert!(SCENES.iter().all(seen), "a scene nobody asked about");
}

#[test]
fn what_plays_next_is_picked_as_it_was() {
    for question in answers("dots_order") {
        let stage = Stage::new(question["width"].as_f64().unwrap());
        let mut chance = chance(&question["seed"]);
        let mut director = Director::default();
        for (i, cue) in question["cues"].as_array().unwrap().iter().enumerate() {
            let ours = director.next(&mut chance, i as f64 * question["every"].as_f64().unwrap(), &stage);
            assert_eq!(ours.name, cue["name"], "number {i}");
            for (ours, theirs) in [(ours.seconds, &cue["seconds"]), (ours.rest, &cue["rest"])] {
                assert!((ours - theirs.as_f64().unwrap()).abs() < 1e-9);
            }
        }
    }
}

#[test]
fn any_scene_can_follow_any_other() {
    let stage = Stage::new(728.0);
    let rest = sums(Frame::rest(&stage));
    for scene in &SCENES {
        for seed in 0..20 {
            let mut state = seed;
            let play = (scene.start)(&mut || roll(&mut state), &stage);
            for t in [0.0, 1.0] {
                let mut frame = Frame::rest(&stage);
                play(t, &stage, &mut frame);
                let same = |(now, rest): (&f64, &f64)| (now - rest).abs() < 0.02 * rest.abs().max(1.0);
                assert!(sums(frame).iter().zip(&rest).all(same), "{} isn't at rest at {t}", scene.name);
            }
        }
    }
}

#[test]
fn they_go_on_where_they_were() {
    let theme = Theme::new(&[], &[]);
    let mut dots = Dots::new(7);
    let mut clock = 100.0;
    for _ in 0..60 * 30 {
        clock += 1.0 / 60.0;
        dots.step(clock, 728.0, &theme, false);
    }
    assert!((dots.waited - 30.0).abs() < 0.05, "{}", dots.waited);
    // The window was hidden for an hour.
    let waited = dots.waited;
    dots.step(clock + 3600.0, 728.0, &theme, false);
    assert!(dots.waited - waited < 0.051);
    // And one so narrow that there is no row has nothing to trip over.
    for _ in 0..60 * 30 {
        clock += 1.0 / 60.0;
        dots.step(clock + 3600.0, 20.0, &theme, false);
    }
}
