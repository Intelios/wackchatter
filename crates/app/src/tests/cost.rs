//! What scrolling costs. A benchmark, so it only runs when asked to:
//!
//! `cargo test --release -p wackchatter scroll_cost -- --ignored --nocapture`
//!
//! It scrolls the made-up chat of 10,000 messages, and with `WACKCHATTER_LIBRARY` set to a copy of
//! a library, the longest chats in that. Only counts and times are printed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};
use rune::{Key, KeyEvent, Mods, Tx};
use wackchatter_engine::session::sample as sessions;
use wackchatter_engine::{Command as Do, Effect, Engine, Folders, View};
use wackchatter_library::sample;
use wackchatter_story::card::work::Section;

use crate::app::App;
use crate::arena::Screen;
use crate::find::Area;
use crate::margin::Tool;
use crate::scenes::{crafting, creating, playing};

const WINDOW: (f32, f32) = (1680.0, 1050.0);
const FPS: f32 = 60.0;
/// What a frame may take, 99 times out of 100 and ever.
const USUALLY: f64 = 8.3;
const EVER: f64 = 16.7;

type Window = HeadlessStepper<App>;

/// The chats worth scrolling, each with everything about it ready.
fn longest(root: &Path, wanted: &[&str]) -> Vec<View> {
    let (wake, woken) = channel();
    let engine = Engine::start(Folders::default(), move || _ = wake.send(()));
    engine.send(Do::OpenLibrary(root.to_owned()));
    let (mut seen, mut view) = (0, View::default());
    let mut wait = |view: &mut View, ready: &dyn Fn(&View) -> bool| {
        while !ready(view) {
            woken.recv_timeout(Duration::from_secs(60)).expect("the engine went quiet");
            if let Some(newer) = engine.newer(seen) {
                (seen, *view) = newer;
            }
        }
    };
    wait(&mut view, &|view| view.background.picture.is_some() && !view.chats.is_empty());
    let mut lines: Vec<_> = view.chats.iter().map(|line| (line.chat.messages, line.chat.id.clone())).collect();
    lines.sort_by_key(|(messages, _)| std::cmp::Reverse(*messages));
    let ids: Vec<String> = match wanted {
        [] => lines.into_iter().take(3).map(|(_, id)| id).collect(),
        some => some.iter().map(|id| (*id).to_owned()).collect(),
    };
    ids.into_iter()
        .enumerate()
        .map(|(n, id)| {
            engine.send(Do::OpenChat(id.clone()));
            wait(&mut view, &|view| view.chat.as_ref().is_some_and(|open| *open.chat == *id));
            // The longest is also looked through, and scrolled with more open beside it.
            if n == 0 {
                let started = Instant::now();
                engine.send(Do::Find(Some(WORD.into())));
                wait(&mut view, &|view| view.finding.as_ref().is_some_and(|found| *found.chat == *id));
                let (many, took) = (view.finding.as_ref().map_or(0, |found| found.hits.len()), started.elapsed());
                println!("\nfound \"{WORD}\" {many} times in {:.0} ms", took.as_secs_f64() * 1000.0);
            } else {
                engine.send(Do::Find(None));
                wait(&mut view, &|view| view.finding.is_none());
            }
            view.clone()
        })
        .collect()
}

/// There is hardly a line without it.
const WORD: &str = "the";

/// Scrolls the chat with what somebody can have open beside it, or behind it.
fn beside(window: &mut Window) -> bool {
    let mut kept = true;
    let mut fling_with = |what: &str, open: &dyn Fn(&mut App, &mut Tx)| {
        window.update(|app, tx| open(app, tx));
        // Whatever moves over to make room has done so.
        window.step_frames(90).expect("frames");
        kept &= fling(window, 9_000.0).report(what);
        window.runtime_mut().wheel(WINDOW.0 / 2.0, WINDOW.1 / 2.0, -1e8);
        window.step_frames(5).expect("frames");
    };
    fling_with("a word marked", &|app, _| app.find_words(Area::Chat, WORD));
    fling_with("beside the preset", &|app, tx| {
        app.leave_find();
        app.open_tool(Some(Tool::Preset), tx);
    });
    fling_with("beside everybody", &|app, tx| app.open_tool(Some(Tool::Characters), tx));
    fling_with("through rain", &|app, tx| {
        app.open_tool(None, tx);
        app.view.background.effect = Some(Effect::Rain);
    });
    window.update(|app, _| app.view.background.effect = None);
    kept
}

/// What a frame is drawn for. It counts towards what the frame takes.
enum Input {
    None,
    Wheel(f32),
    /// The same somewhere else than in the middle: so far from the left.
    WheelAt(f32, f32),
    Pointer(f32, f32),
    Secondary(f32, f32),
    Letter(char),
    Key(Key),
}

/// A stretch of frames, and what each cost in milliseconds.
#[derive(Default)]
struct Stretch {
    cpu: Vec<f64>,
    /// From its start until the graphics chip was done with it.
    whole: Vec<f64>,
    /// What the graphics chip spent on all of them.
    gpu: f64,
}

impl Stretch {
    fn of(window: &mut Window, frames: impl FnOnce(&mut Window, &mut dyn FnMut(&mut Window, Input))) -> Self {
        let mut stretch = Self::default();
        let before = gpu_time();
        frames(window, &mut |window, input| {
            let started = Instant::now();
            match input {
                Input::None => {}
                Input::Wheel(by) => window.runtime_mut().wheel(WINDOW.0 / 2.0, WINDOW.1 / 2.0, by),
                Input::WheelAt(x, by) => window.runtime_mut().wheel(x, WINDOW.1 / 2.0, by),
                Input::Pointer(x, y) => window.runtime_mut().pointer_move(x, y),
                Input::Secondary(x, y) => {
                    window.runtime_mut().secondary_down(x, y);
                    window.runtime_mut().secondary_up(x, y);
                }
                Input::Letter(letter) => {
                    let key = Key::Text(letter.to_string());
                    window.runtime_mut().key(KeyEvent { key, mods: Mods::default() });
                }
                Input::Key(key) => window.runtime_mut().key(KeyEvent { key, mods: Mods::default() }),
            }
            let input = started.elapsed().as_secs_f64() * 1000.0;
            let timings = window.step_frame().expect("a frame");
            stretch.whole.push(started.elapsed().as_secs_f64() * 1000.0);
            stretch.cpu.push(input + timings.total_cpu_ms());
        });
        stretch.gpu = gpu_time() - before;
        stretch
    }

    /// One line of the table, and whether it kept to what a frame may take.
    fn report(&self, what: &str) -> bool {
        let spread = |all: &[f64]| {
            let mut all = all.to_vec();
            all.sort_by(f64::total_cmp);
            let at = |share: f64| all[((all.len() - 1) as f64 * share).round() as usize];
            [at(0.5), at(0.99), at(1.0)]
        };
        let (cpu, whole) = (spread(&self.cpu), spread(&self.whole));
        let gpu = self.gpu / self.cpu.len() as f64;
        let kept = cpu[1] < USUALLY && gpu < USUALLY && cpu[2] < EVER && whole[2] < 2.0 * EVER;
        let [cpu, whole] = [cpu, whole].map(|[half, most, worst]| format!("{half:6.2} {most:6.2} {worst:6.2}"));
        let kept_it = if kept { "kept" } else { "MISSED" };
        println!("  {what:<20} {:>4} frames   cpu {cpu}   gpu {gpu:5.2}   both {whole}   {kept_it}", self.cpu.len());
        kept
    }
}

/// What the graphics chip has spent on this program so far, in milliseconds, as macOS counts it.
fn gpu_time() -> f64 {
    let listed = Command::new("ioreg").args(["-r", "-c", "AGXDeviceUserClient", "-l"]).output().expect("ioreg");
    let listed = String::from_utf8_lossy(&listed.stdout);
    let ours = format!("\"IOUserClientCreator\" = \"pid {},", std::process::id());
    let mut usage = "";
    let mut total = 0.0;
    for line in listed.lines() {
        if line.contains("\"AppUsage\"") {
            usage = line;
        } else if line.contains(&ours) {
            let times = usage.split("\"accumulatedGPUTime\"=").skip(1);
            total += times
                .filter_map(|time| time.split(|c: char| !c.is_ascii_digit()).next()?.parse::<f64>().ok())
                .sum::<f64>();
        }
    }
    total / 1e6
}

/// Flicks of two fingers, as macOS reports one: fast at first, then slower and slower.
fn fling(window: &mut Window, speed: f32) -> Stretch {
    Stretch::of(window, |window, step| {
        for _ in 0..2 {
            let mut speed = speed;
            while speed.abs() > 200.0 {
                step(window, Input::Wheel(speed / FPS));
                speed *= 0.965;
            }
        }
    })
}

/// The first and the last row of the list that are in the window, once it is sure that nothing
/// between them is missing.
fn rows_in_view(window: &Window) -> (usize, usize) {
    let plan = &window.state().plan;
    let names = (0..plan.len()).filter_map(|place| Some((crate::chat::name_at(plan, place)?, place)));
    let index: HashMap<_, _> = names.collect();
    let (mut first, mut last, mut covered) = (usize::MAX, 0, Vec::new());
    for element in &window.runtime().elements() {
        let Some(row) = element.key.as_deref().and_then(|key| index.get(key)) else { continue };
        let [_, y, _, height] = element.rect;
        if y + height > 0.0 && y < WINDOW.1 {
            first = first.min(*row);
            last = last.max(*row);
            covered.push((y, y + height));
        }
    }
    covered.sort_by(|a, b| a.0.total_cmp(&b.0));
    // From below the cover's reach to the end of the window there is always a message.
    let mut reached = covered.first().map_or(WINDOW.1, |(top, _)| *top);
    if first > 0 {
        assert!(reached <= 0.5, "nothing drawn for the first {reached} points, above row {first}");
    }
    for (top, bottom) in covered {
        assert!(top - reached < 1.0, "a gap of {} points", top - reached);
        reached = reached.max(bottom);
    }
    if last + 1 < plan.len() {
        assert!(reached >= WINDOW.1 - 0.5, "nothing drawn below {reached}, after row {last}");
    }
    (first, last)
}

/// Takes the scroll bar and pulls it from one end to the other in a second.
fn drag(window: &mut Window, up: bool) -> Stretch {
    let all_the_way = if up { -1e8 } else { 1e8 };
    window.runtime_mut().wheel(WINDOW.0 / 2.0, WINDOW.1 / 2.0, all_the_way);
    window.step_frames(5).expect("frames");
    // It shows itself once the pointer is near.
    let x = WINDOW.0 - 6.0;
    window.runtime_mut().pointer_move(x, if up { WINDOW.1 - 14.0 } else { 14.0 });
    window.step_frames(20).expect("frames");
    let bar = window.runtime().elements().into_iter().find(|part| part.key.as_deref() == Some("thumb")).expect("a bar");
    let [bar_x, bar_y, bar_w, bar_h] = bar.rect;
    assert!(bar_x + bar_w <= WINDOW.0, "the bar is outside the window, at {bar_x}");
    // Held by its middle, and pulled as far as it goes.
    let from = bar_y + bar_h / 2.0;
    let to = if up { bar_h / 2.0 } else { WINDOW.1 - bar_h / 2.0 };
    window.runtime_mut().pointer_move(x, from);
    window.runtime_mut().pointer_down(x, from);
    window.step_frames(3).expect("frames");
    let steps = FPS as usize;
    let dragged = Stretch::of(window, |window, frame| {
        let mut before = rows_in_view(window).0;
        for step in 1..=steps {
            let y = from + (to - from) * step as f32 / steps as f32;
            frame(window, Input::Pointer(x, y));
            let now = rows_in_view(window).0;
            assert!(if up { now <= before } else { now >= before }, "it jumped back, from row {before} to {now}");
            before = now;
        }
    });
    window.runtime_mut().pointer_up(x, to);
    window.runtime_mut().pointer_move(WINDOW.0 / 2.0, WINDOW.1 / 2.0);
    window.step_frames(5).expect("frames");
    let rows = window.state().plan.len();
    let (first, last) = rows_in_view(window);
    assert!(if up { first == 0 } else { last + 1 == rows }, "it stopped short, at rows {first} to {last} of {rows}");
    dragged
}

fn config() -> HeadlessStepperConfig {
    let config = HeadlessStepperConfig::default().size(WINDOW.0, WINDOW.1).scale(2.0).fps(FPS.into());
    config.dark(true).gpu_timestamps(true)
}

#[test]
#[ignore = "a benchmark; needs a GPU"]
fn scroll_cost() {
    let made_up = tempfile::tempdir().expect("a folder");
    sample::write(made_up.path(), true).expect("a made-up library");
    let mut chats = longest(made_up.path(), &[sample::ENDLESS]);
    if let Some(root) = std::env::var_os("WACKCHATTER_LIBRARY") {
        chats.extend(longest(Path::new(&root), &[]));
    }
    let mut window = crate::window(crate::spec()).headless_stepper(config()).expect("a GPU");
    window.step_frames(10).expect("frames");

    println!("\nms a frame: the middle one, 99 in 100, and the worst; for the graphics chip, on average");
    let mut kept = true;
    for view in chats {
        let chat = view.chat.clone().expect("a chat");
        let letters: usize = chat.rows.iter().map(|row| row.text.len()).sum();
        let rows: usize = chat.rows.iter().map(|row| row.pieces.len()).sum();
        println!("{} messages in {rows} rows, {} KB of text", chat.rows.len(), letters / 1024);
        drop(chat);
        let finds = view.finding.is_some();

        let started = Instant::now();
        window.update(|app, _| app.show(view));
        let opening = window.step_frame().expect("a frame");
        let opened = started.elapsed().as_secs_f64() * 1000.0;
        println!("  opened in {opened:.1} ms, {:.1} of them cpu", opening.total_cpu_ms());
        // The picture and the heights arrive while it is already there to read.
        let settling = Stretch::of(&mut window, |window, step| {
            let mut frames = 0;
            while window.state().is_busy() || frames < 60 {
                step(window, Input::None);
                frames += 1;
            }
            // What was measured last is taken in by the next frame.
            step(window, Input::None);
        });
        println!("  ready in {:.0} ms", started.elapsed().as_secs_f64() * 1000.0);
        kept &= settling.report("settling");
        kept &= fling(&mut window, 9_000.0).report("flung up");
        kept &= fling(&mut window, 24_000.0).report("flung up, hard");
        kept &= fling(&mut window, -24_000.0).report("flung back down");
        kept &= drag(&mut window, true).report("bar, bottom to top");
        kept &= drag(&mut window, false).report("bar, top to bottom");
        kept &= drag(&mut window, true).report("bar, up again");
        drag(&mut window, false);
        if finds {
            kept &= beside(&mut window);
        }
    }
    println!("{}", if kept { "all kept" } else { "some missed" });
}

/// Goes along the line at Home with the pointer, as somebody does who looks for whom to talk to.
#[test]
#[ignore = "a benchmark; needs a GPU"]
fn home_cost() {
    let made_up = tempfile::tempdir().expect("a folder");
    sample::write(made_up.path(), false).expect("a made-up library");
    sample::village(made_up.path()).expect("a village");
    let root = std::env::var_os("WACKCHATTER_LIBRARY").map_or_else(|| made_up.path().to_owned(), PathBuf::from);
    let (wake, woken) = channel();
    let mut window = crate::window(crate::spec()).headless_stepper(config()).expect("a GPU");
    let started = Instant::now();
    window.update(|app, _| app.start(Some(root), Folders::default(), Arc::new(move || _ = wake.send(()))));
    let mut first = None;
    while !(window.state().is_home() && !window.state().view.people.is_empty() && !window.state().is_busy()) {
        window.step_frame().expect("a frame");
        if first.is_none() && !window.state().view.people.is_empty() {
            first = Some(started.elapsed());
        }
        assert!(started.elapsed() < Duration::from_secs(20), "Home never came");
        let _ = woken.recv_timeout(Duration::from_millis(2));
    }
    let [first, all] = [first.unwrap_or_default(), started.elapsed()].map(|took| took.as_secs_f64() * 1000.0);
    println!("\neverybody after {first:.0} ms, their pictures after {all:.0} ms");
    window.step_frames(60).expect("frames");

    println!("ms a frame: the middle one, 99 in 100, and the worst; for the graphics chip, on average");
    let mut kept = true;
    let resting = Stretch::of(&mut window, |window, step| (0..60).for_each(|_| step(window, Input::None)));
    kept &= resting.report("nothing moves");
    for (what, seconds) in [("along the line", 3.0), ("along it, quickly", 0.8)] {
        let along = Stretch::of(&mut window, |window, step| {
            let frames = (seconds * FPS) as usize;
            for frame in (0..frames).chain((0..frames).rev()) {
                let x = 520.0 + (WINDOW.0 - 600.0) * frame as f32 / frames as f32;
                step(window, Input::Pointer(x, 400.0));
            }
        });
        kept &= along.report(what);
    }
    let meeting = Stretch::of(&mut window, |window, step| {
        for _ in 0..4 {
            window.update(|app, _| app.meet_somebody());
            (0..40).for_each(|_| step(window, Input::None));
        }
    });
    kept &= meeting.report("somebody new");
    for (tool, what) in [(Tool::Preset, "the preset beside it"), (Tool::Characters, "everybody beside it")] {
        let beside = Stretch::of(&mut window, |window, step| {
            for tool in [Some(tool), None, Some(tool), None] {
                window.update(|app, tx| app.open_tool(tool, tx));
                (0..50).for_each(|_| step(window, Input::None));
            }
        });
        kept &= beside.report(what);
    }
    println!("{}", if kept { "all kept" } else { "some missed" });
}

/// Goes through a session with a Co-Creator that is far longer than any, on a card and on a preset, and has it write.
#[test]
#[ignore = "a benchmark; needs a GPU"]
fn session_cost() {
    let mut window = crate::window(crate::spec()).headless_stepper(config()).expect("a GPU");
    window.step_frames(10).expect("frames");
    println!("\nms a frame: the middle one, 99 in 100, and the worst; for the graphics chip, on average");
    let mut kept = true;
    for (id, what) in [(sessions::LETTERS, "a card"), (sessions::EVENINGS, "a preset")] {
        window.update(|app, _| creating::endless(app, id));
        window.step_frames(120).expect("frames");
        let talk = window.state().session().expect("a session").talk.len();
        println!("{what}, with {talk} messages");
        // The conversation is on the left, and what it is about right of the middle.
        for (part, x) in [("conversation", 0.12), ("draft", 0.55)] {
            for (way, speed) in [("up", 9_000.0), ("down", -24_000.0), ("up, hard", 24_000.0), ("back", -9_000.0)] {
                let flung = Stretch::of(&mut window, |window, step| {
                    let mut speed: f32 = speed;
                    while speed.abs() > 200.0 {
                        step(window, Input::WheelAt(WINDOW.0 * x, speed / FPS));
                        speed *= 0.965;
                    }
                });
                kept &= flung.report(&format!("{part}, {way}"));
            }
        }
        window.runtime_mut().wheel(WINDOW.0 * 0.12, WINDOW.1 / 2.0, 1e8);
        window.step_frames(30).expect("frames");
        let paragraph =
            "“You’ll have to knock,” says Hester, not looking up. The bell has been broken since spring. ".repeat(4);
        let words = format!("{paragraph}\n\n").repeat(6);
        let ends: Vec<usize> = words.char_indices().map(|(at, _)| at).step_by(12).collect();
        let writing = Stretch::of(&mut window, |window, step| {
            for end in ends {
                window.update(|app, _| creating::writes(app, &words[..end]));
                step(window, Input::None);
            }
        });
        kept &= writing.report("it writes");
    }
    println!("{}", if kept { "all kept" } else { "some missed" });
}

/// Goes through the Studio with a few hundred cards on the desk, and writes on one that is far longer
/// than any.
#[test]
#[ignore = "a benchmark; needs a GPU"]
fn studio_cost() {
    let mut window = crate::window(crate::spec()).headless_stepper(config()).expect("a GPU");
    window.step_frames(10).expect("frames");
    println!("\nms a frame: the middle one, 99 in 100, and the worst; for the graphics chip, on average");
    let mut kept = true;
    window.update(|app, _| crafting::endless(app, None));
    window.step_frames(120).expect("frames");
    let fling = |window: &mut Window, what: &str| {
        let flung = Stretch::of(window, |window, step| {
            for mut speed in [-9_000.0_f32, 24_000.0, -24_000.0, 9_000.0] {
                while speed.abs() > 200.0 {
                    step(window, Input::Wheel(speed / FPS));
                    speed *= 0.965;
                }
            }
        });
        flung.report(what)
    };
    kept &= fling(&mut window, "every card");
    for (section, field) in [
        (Section::Definition, "studio Text(\"description\")"),
        (Section::Greetings, "studio Text(\"first_mes\")"),
        (Section::Examples, "studio Said(0, 0)"),
        (Section::Metadata, "studio Adding(\"tags\")"),
        (Section::Lorebook, "entry text"),
    ] {
        window.update(|app, _| crafting::endless(app, Some(section)));
        window.step_frames(120).expect("frames");
        kept &= fling(&mut window, section.name());
        window.runtime_mut().wheel(WINDOW.0 / 2.0, WINDOW.1 / 2.0, 1e8);
        window.step_frames(60).expect("frames");
        window.runtime_mut().click(field);
        window.step_frames(10).expect("frames");
        let typing = Stretch::of(&mut window, |window, step| {
            for letter in "The lamp is out, and somebody has to go up. ".repeat(3).chars() {
                step(window, Input::Letter(letter));
            }
        });
        kept &= typing.report("writing there");
    }
    println!("{}", if kept { "all kept" } else { "some missed" });
}

/// Writes on a card that is far longer than any, with something wrong in every line: once with nobody looking after the
/// words, and once as it is.
#[test]
#[ignore = "a benchmark; needs a GPU"]
fn spell_cost() {
    const FIELD: &str = "studio Text(\"description\")";
    const PROSE: &str = "She keeps teh *good* ink for people who lie well. “You’ll want the grey paper, {{user}},” says \
                         {{char}}, and has it out befor anybody has said what for. They lost there way, she wont. ";
    let mut window = crate::window(crate::spec()).headless_stepper(config()).expect("a GPU");
    window.step_frames(10).expect("frames");
    println!("\nms a frame: the middle one, 99 in 100, and the worst; for the graphics chip, on average");
    let mut kept = true;
    for (what, text) in [("many lines", format!("{PROSE}\n\n").repeat(200)), ("one line", PROSE.repeat(30))] {
        println!("{} KB in {what}", text.len() / 1024);
        for looks in [false, true] {
            let name = |what: &str| format!("{what}{}", if looks { "" } else { ", no speller" });
            window.update(|app, _| {
                crafting::about(app, &text);
                app.view.vocabulary = app.view.vocabulary.take().filter(|_| looks);
            });
            let opening = Stretch::of(&mut window, |window, step| (0..60).for_each(|_| step(window, Input::None)));
            opening.report(&name("opening it"));
            let marks = window.state().spelling.seen(FIELD).len();
            assert_eq!(marks > 80, looks, "{marks} marks");
            window.runtime_mut().click(FIELD);
            window.step_frames(10).expect("frames");
            let typing = Stretch::of(&mut window, |window, step| {
                for letter in "Teh lamp is out, and sombody has to go up. ".repeat(6).chars() {
                    step(window, Input::Letter(letter));
                }
            });
            kept &= typing.report(&name("writing"));
        }
        let [left, top, _, tall] = window.runtime_mut().input_caret(FIELD).expect("a caret");
        // The last word but three, which is wrong.
        let menu = Stretch::of(&mut window, |window, step| {
            for _ in 0..20 {
                step(window, Input::Secondary(left - 160.0, top + tall / 2.0));
                step(window, Input::None);
                step(window, Input::Key(Key::Escape));
            }
        });
        kept &= menu.report("a right click");
    }
    println!("{}", if kept { "all kept" } else { "some missed" });
}

/// Looks for a word that is there thousands of times, on a card and in a conversation that are far longer than any.
#[test]
#[ignore = "a benchmark; needs a GPU"]
fn find_cost() {
    let mut window = crate::window(crate::spec()).headless_stepper(config()).expect("a GPU");
    window.step_frames(10).expect("frames");
    println!("\nms a frame: the middle one, 99 in 100, and the worst; for the graphics chip, on average");
    let mut kept = true;
    for (area, x) in [(Area::Studio, 0.5), (Area::Draft, 0.55), (Area::Talk, 0.12)] {
        window.update(|app, _| match area {
            Area::Studio => crafting::endless(app, Some(Section::Definition)),
            _ => {
                app.leave_find();
                app.studio = crate::studio::Studio::default();
                creating::endless(app, sessions::LETTERS);
            }
        });
        window.step_frames(120).expect("frames");
        let typing = Stretch::of(&mut window, |window, step| {
            for words in ["s", "sh", "she", "she ", "she k", "she ke", "she", "t", "th", "the"].repeat(6) {
                window.update(|app, _| app.find_words(area, words));
                (0..3).for_each(|_| step(window, Input::None));
            }
        });
        let many = window.state().island.find.looks.borrow().so_far().expect("something was looked for").1;
        println!("{area:?}, with {many} of them");
        kept &= typing.report("another word");
        let flung = Stretch::of(&mut window, |window, step| {
            for mut speed in [-9_000.0_f32, 24_000.0, -24_000.0, 9_000.0] {
                while speed.abs() > 200.0 {
                    step(window, Input::WheelAt(WINDOW.0 * x, speed / FPS));
                    speed *= 0.965;
                }
            }
        });
        kept &= flung.report("flung");
        let stepping = Stretch::of(&mut window, |window, step| {
            for _ in 0..30 {
                window.update(|app, tx| app.find_next(true, tx));
                (0..6).for_each(|_| step(window, Input::None));
            }
        });
        kept &= stepping.report("one after another");
    }
    println!("{}", if kept { "all kept" } else { "some missed" });
}

/// Goes through the Arena after 1,500 rounds, and has two replies written there.
#[test]
#[ignore = "a benchmark; needs a GPU"]
fn arena_cost() {
    let mut window = crate::window(crate::spec()).headless_stepper(config()).expect("a GPU");
    window.step_frames(10).expect("frames");
    println!("\nms a frame: the middle one, 99 in 100, and the worst; for the graphics chip, on average");
    let mut kept = true;
    window.update(|app, _| playing::endless(app, Screen::Board));
    window.step_frames(120).expect("frames");
    for screen in [Screen::Board, Screen::Cups, Screen::Setup] {
        window.update(|app, _| app.show_arena(screen));
        window.step_frames(60).expect("frames");
        let flung = Stretch::of(&mut window, |window, step| {
            for mut speed in [-9_000.0_f32, 24_000.0, -24_000.0, 9_000.0] {
                while speed.abs() > 200.0 {
                    step(window, Input::Wheel(speed / FPS));
                    speed *= 0.965;
                }
            }
        });
        kept &= flung.report(screen.name());
        let along = Stretch::of(&mut window, |window, step| {
            for frame in 0..180 {
                let part = frame as f32 / 180.0;
                step(window, Input::Pointer(WINDOW.0 * (0.1 + 0.8 * part), 100.0 + 900.0 * part));
            }
        });
        kept &= along.report("the pointer over it");
    }
    let turning = Stretch::of(&mut window, |window, step| {
        for screen in [Screen::Board, Screen::Bench, Screen::Cups, Screen::Setup, Screen::Board] {
            window.update(|app, _| app.show_arena(screen));
            (0..20).for_each(|_| step(window, Input::None));
        }
    });
    kept &= turning.report("from one to another");
    window.update(|app, _| playing::blind(app, playing::Stands::Writing));
    window.step_frames(60).expect("frames");
    let words =
        "“You’ll have to knock,” says Hester, not looking up. *The bell has been broken since spring.* ".repeat(30);
    let writing = Stretch::of(&mut window, |window, step| {
        for end in (0..words.len()).filter(|end| words.is_char_boundary(*end)).step_by(12) {
            window.update(|app, _| playing::writes(app, &words[..end]));
            step(window, Input::None);
        }
    });
    kept &= writing.report("two are written");
    println!("{}", if kept { "all kept" } else { "some missed" });
}
