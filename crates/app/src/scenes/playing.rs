//! The Arena on a made-up library, with rounds, tournaments and a pool in it.

use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::Duration;

use rune::Tx;
use wackchatter_engine::arena::{Arena as Shown, Bout, By, Fight, Progress, Reply};
use wackchatter_engine::{Command, Engine, Folders, Pictures, Pieces, Play, View};
use wackchatter_library::{Library, sample};
use wackchatter_story::arena::Verdict;
use wackchatter_story::arena::ratings::Move;

use super::fresh_folder;
use crate::app::App;
use crate::arena::{self, Screen};
use crate::popup::{Pane, Popup};

/// What puts rounds into a library.
type Played = fn(&Library, i64) -> wackchatter_library::Result<()>;

/// Shows a part of it.
pub fn screen(app: &mut App, screen: Screen) {
    show(app, |_| Vec::new(), |_| {});
    app.show_arena(screen);
}

/// Shows a round again, with both replies.
pub fn round(app: &mut App) {
    let last = |shown: &Shown| shown.board.replay.rounds.last().map(|round| Arc::clone(&round.id));
    show(app, |shown| vec![Play::Reread(last(shown))], |_| {});
}

/// Shows the board for one character alone.
pub fn only(app: &mut App) {
    show(app, |shown| vec![Play::Only(shown.board.faces.first().cloned())], |_| {});
}

/// How a round stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    Writing,
    Written,
    Failed,
    Decided,
}

/// Shows a blind round.
pub fn blind(app: &mut App, stands: Stands) {
    show(app, reads_last, |shown| {
        let mut bout = bout(shown, 2, stands == Stands::Decided);
        for (at, side) in bout.sides.iter_mut().enumerate() {
            let side = Arc::make_mut(side);
            match stands {
                Stands::Writing => {
                    side.state = if at == 0 { Progress::Writing } else { Progress::Waiting };
                    if at == 1 {
                        (side.pieces, side.marks) = (Pieces::default(), Arc::default());
                    }
                }
                Stands::Failed if at == 1 => {
                    side.state = Progress::Failed;
                    (side.pieces, side.marks) = (Pieces::default(), Arc::default());
                }
                _ => {}
            }
        }
        shown.busy = stands == Stands::Writing;
        shown.blind.visit = [Verdict::Left, Verdict::Tie, Verdict::Right, Verdict::Bad, Verdict::Left].into();
        shown.blind.bout = Some(Arc::new(bout));
        if stands == Stands::Decided {
            shown.blind.verdict = Some(Verdict::Left);
            shown.blind.moves = Some([Move { before: 1_504, after: 1_519 }, Move { before: 1_538, after: 1_523 }]);
        }
    });
    app.show_arena(Screen::Bench);
    app.finish_counting();
}

/// Has both say this much so far.
#[cfg(test)]
pub fn writes(app: &mut App, so_far: &str) {
    let Some(shown) = &mut app.view.arena else { return };
    if let Some(bout) = &mut Arc::make_mut(shown).blind.bout {
        for side in &mut Arc::make_mut(bout).sides {
            let side = Arc::make_mut(side);
            side.state = Progress::Writing;
            side.arrive(so_far);
        }
    }
}

/// Shows models beside each other with their names, or the way there.
pub fn labelled(app: &mut App, many: usize) {
    show(app, reads_last, |shown| {
        if many > 0 {
            shown.bench = [Arc::new(bout(shown, many, true)), Arc::new(bout(shown, many, true))].into();
        }
    });
    app.show_arena(Screen::Bench);
    app.show_names(true);
}

/// Shows a match of the tournament that isn't over.
pub fn fight(app: &mut App) {
    show(app, reads_last, |shown| {
        let Some(cup) = shown.cups.list.first() else { return };
        let (id, bout) = (Arc::clone(&cup.tournament.id), Arc::new(bout(shown, 2, true)));
        let fight = Fight { cup: id, stage: 0, place: 1, again: true, bout, verdict: Some(Verdict::Right) };
        shown.cups.fight = Some(Arc::new(fight));
    });
    app.show_arena(Screen::Cups);
}

/// Shows where a tournament is drawn up.
pub fn plan(app: &mut App) {
    screen(app, Screen::Cups);
    app.plan_cup();
}

pub fn pool(app: &mut App) {
    screen(app, Screen::Board);
    app.popup = Some(Popup::Island(Pane::Pool));
}

/// Shows a part of one with more rounds than anybody plays.
#[cfg(test)]
pub fn endless(app: &mut App, screen: Screen) {
    let (view, pictures) = read(Some(sample::endless_arena), |_| Vec::new());
    put(app, view, pictures);
    app.show_arena(screen);
}

/// Shows the Arena before anything was done there.
pub fn empty(app: &mut App, screen: Screen) {
    let (view, pictures) = read(None, |_| Vec::new());
    put(app, view, pictures);
    app.show_arena(screen);
}

fn reads_last(shown: &Shown) -> Vec<Play> {
    vec![Play::Reread(shown.board.replay.rounds.last().map(|round| Arc::clone(&round.id)))]
}

/// Replies to the same line, taken from the round that is read again.
fn bout(shown: &mut Shown, many: usize, named: bool) -> Bout {
    let reads = shown.reads.clone().expect("a round that is read again");
    let ids: Vec<Arc<str>> = shown.pool().map(|one| Arc::clone(&one.id)).collect();
    let side = |at: usize| {
        let pieces = Pieces::clone(&reads.sides[at % 2]);
        let by = named.then(|| By {
            contender: Arc::clone(&ids[at % ids.len()]),
            model: shown.everybody[at % ids.len()].model.clone(),
            words: 148 + 23 * at,
            took: Some(Duration::from_millis(3_200 + 900 * at as u64)),
            dollars: Some(0.0021 * (at + 1) as f64),
            why: None,
        });
        let marks = (0..pieces.len() as u64).collect();
        Arc::new(Reply { state: Progress::Done, pieces, marks, by })
    };
    Bout {
        id: format!("bout of {many}").into(),
        card: Arc::clone(&reads.round.card),
        cue: Arc::clone(&reads.cue),
        sides: (0..many).map(side).collect(),
    }
}

fn show(app: &mut App, plays: impl FnOnce(&Shown) -> Vec<Play>, change: impl FnOnce(&mut Shown)) {
    let (mut view, pictures) = read(Some(sample::arena), plays);
    if let Some(shown) = &mut view.arena {
        change(Arc::make_mut(shown));
    }
    put(app, view, pictures);
}

fn put(app: &mut App, view: View, pictures: Arc<Pictures>) {
    app.pictures = Some(pictures);
    // Another library than the last one begins with nothing open.
    app.show(view.clone());
    app.come_to_arena(&mut Tx::default());
    app.show(view);
}

fn read(played: Option<Played>, plays: impl FnOnce(&Shown) -> Vec<Play>) -> (View, Arc<Pictures>) {
    const SOON: Duration = Duration::from_secs(30);
    let root = fresh_folder();
    sample::write(&root, false).expect("a made-up library");
    sample::village(&root).expect("a village");
    if let Some(played) = played {
        // The last sitting only counts as one while it isn't long ago.
        let now = std::time::UNIX_EPOCH.elapsed().map_or(0, |since| since.as_millis() as i64);
        played(&Library::open(&root).expect("the library"), now).expect("rounds");
    }
    let (wake, woken) = channel();
    let engine = Engine::start(Folders::default(), move || _ = wake.send(()));
    engine.send(Command::OpenLibrary(root.clone()));
    let told = engine.send(Command::Arena(Play::Look(true)));
    let (mut seen, mut view) = (0, View::default());
    let mut until = |ready: &dyn Fn(&View) -> bool| {
        while !ready(&view) {
            woken.recv_timeout(SOON).expect("the engine went quiet");
            if let Some(newer) = engine.newer(seen) {
                (seen, view) = newer;
            }
        }
        view.clone()
    };
    let there = until(&|view| {
        let drawn = view.people.iter().all(|person| person.who.portrait.is_some());
        drawn && view.heard >= told && view.arena.as_ref().is_some_and(|shown| shown.board.sure)
    });
    let shown = there.arena.expect("the Arena");
    let told = plays(&shown).into_iter().map(|play| engine.send(Command::Arena(play))).last().unwrap_or(told);
    let view = until(&|view| {
        let sure = view.arena.as_ref().is_some_and(|shown| shown.board.sure);
        sure && view.heard >= told && view.vocabulary.is_some()
    });
    let pictures = Arc::clone(engine.pictures());
    let mut asked = 0;
    for person in view.people.iter() {
        for cut in arena::cuts() {
            if pictures.get(&person.facts.path, person.facts.modified, cut).is_none() {
                asked += 1;
                while pictures.made() < asked {
                    woken.recv_timeout(SOON).expect("the pictures never came");
                }
            }
        }
    }
    drop(engine);
    let _ = std::fs::remove_dir_all(&root);
    (view, pictures)
}
