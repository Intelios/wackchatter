//! Where every piece of a chat is in its list, and how tall it is before anybody scrolls to it.
//!
//! A list that has to guess at its rows has a scroll bar that jumps, and lays out more of them than
//! it needs. So when a chat opens, all of it is laid out on other threads, by the same code that
//! draws it, and only the heights are kept.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::thread;

use jiff::Zoned;
use rune::{AppSpec, Cx, El, Env, Latest, Waker, col};
use wackchatter_engine::{Row, Transcript};

use super::message::{Edits, Sight, Stance, piece};
use crate::dates::Dates;
use crate::fonts::{FAMILIES, FONTS};
use crate::island::Marks;
use crate::theme::Theme;

/// Threads to measure on, leaving some for the window and the engine.
const THREADS: usize = 4;
/// Pieces laid out together. More would hold up a thread whose work is no longer wanted.
const BATCH: usize = 32;

/// Which piece of which message a row of the list is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub message: usize,
    pub piece: usize,
}

/// Every message of a chat. The same ones are the same place in memory.
type Rows = Arc<[Arc<Row>]>;

/// The room messages are laid out in: how wide it is, and how many pixels a point has.
type Room = (f32, f32);

/// How tall the pieces of each message are, by its revision.
type Known = HashMap<u64, Box<[f32]>>;

/// A height nobody has measured yet.
const UNKNOWN: f32 = f32::NAN;

/// A message of a chat. The one after the last is the reply that is being written.
pub fn row(chat: &Transcript, message: usize) -> Option<&Arc<Row>> {
    let coming = || chat.live.as_ref().filter(|_| message == chat.rows.len())?.row.as_ref();
    chat.rows.get(message).or_else(coming)
}

/// How many pieces there are of the reply that is being written.
fn coming(chat: &Transcript) -> usize {
    let Some(live) = &chat.live else { return 0 };
    // Until there is something to read, one thing stands for all of it.
    live.row.as_ref().map_or(0, |row| if live.is_silent() { 1 } else { row.pieces.len() })
}

#[derive(Default)]
pub struct Plan {
    chat: Option<Arc<Transcript>>,
    places: Rc<[Place]>,
    /// For the room they were measured in. The reply that is being written is another height with
    /// every word, so it has places and no heights.
    heights: Vec<f32>,
    measured_in: Room,
    /// Goes up with every change to the places or the heights.
    pub version: u64,
    crew: Latest<(Room, Known)>,
    /// The newest request, which the crew looks at to see whether theirs is still it.
    wanted: Arc<AtomicU64>,
    /// What that was for.
    asked: RefCell<Option<(Rows, Room)>>,
}

impl Plan {
    pub fn start(&self, wake: Waker) {
        self.crew.set_waker(wake);
    }

    /// Lays a chat out as a list. What is known of messages that haven't changed is kept.
    pub fn show(&mut self, chat: Option<&Arc<Transcript>>) {
        let before = self.chat.take();
        let coming = chat.map_or(0, |chat| coming(chat));
        if let (Some(before), Some(chat)) = (&before, chat)
            && Arc::ptr_eq(&before.rows, &chat.rows)
            && self.places.len() == self.heights.len() + coming
        {
            self.chat = Some(Arc::clone(chat));
            return;
        }
        let old: &[Arc<Row>] = before.as_ref().map_or(&[], |before| &before.rows);
        let new: &[Arc<Row>] = chat.map_or(&[], |chat| &chat.rows);
        // Chats change at their end, so nearly all of one is where it was.
        let same = old.iter().zip(new).take_while(|(old, new)| Arc::ptr_eq(old, new)).count();
        let known = self.known(old, same);
        let kept: usize = new[..same].iter().map(|row| row.pieces.len()).sum();
        let mut places = self.places[..kept].to_vec();
        self.heights.truncate(kept);
        for (message, row) in new.iter().enumerate().skip(same) {
            places.extend((0..row.pieces.len()).map(|piece| Place { message, piece }));
            match known.get(&row.revision) {
                Some(heights) => self.heights.extend(heights.iter()),
                None => self.heights.extend(row.pieces.iter().map(|_| UNKNOWN)),
            }
        }
        places.extend((0..coming).map(|piece| Place { message: new.len(), piece }));
        self.places = places.into();
        self.chat = chat.cloned();
        self.version += 1;
    }

    /// The heights of the messages from this one on.
    fn known(&self, rows: &[Arc<Row>], from: usize) -> Known {
        let mut at = rows[..from].iter().map(|row| row.pieces.len()).sum();
        let mut known = Known::new();
        for row in &rows[from..] {
            let heights = &self.heights[at..at + row.pieces.len()];
            at += heights.len();
            if heights.iter().all(|height| height.is_finite()) {
                known.insert(row.revision, heights.into());
            }
        }
        known
    }

    pub fn places(&self) -> &Rc<[Place]> {
        &self.places
    }

    pub fn len(&self) -> usize {
        self.places.len()
    }

    /// The message a row of the list is part of, and which piece of it.
    pub fn at(&self, place: usize) -> Option<(&Arc<Row>, Place)> {
        let place = *self.places.get(place)?;
        Some((row(self.chat.as_ref()?, place.message)?, place))
    }

    /// What the row with this piece is called.
    pub fn name_of(&self, place: Place) -> Option<String> {
        let row = self.places.binary_search_by_key(&(place.message, place.piece), |one| (one.message, one.piece));
        Some(super::name_at(self, row.ok()?)?.into_owned())
    }

    pub fn height(&self, place: usize) -> Option<f32> {
        self.heights.get(place).copied().filter(|height| height.is_finite())
    }

    /// Whether the heights are from a room of another size. Then they are only a good guess.
    pub fn is_stale(&self, width: f32, scale: f32) -> bool {
        self.measured_in != (width, scale)
    }

    /// Has whatever isn't known in this room measured.
    pub fn want(&self, width: f32, scale: f32) {
        let Some(chat) = &self.chat else { return };
        let room = (width, scale);
        if self.asked.borrow().as_ref().is_some_and(|(rows, asked)| Arc::ptr_eq(rows, &chat.rows) && *asked == room) {
            return;
        }
        *self.asked.borrow_mut() = Some((Arc::clone(&chat.rows), room));
        let stale = self.is_stale(width, scale);
        let unknown = |(place, height): (&Place, &f32)| (stale || !height.is_finite()).then_some(place.message);
        let mut messages: Vec<_> = self.places.iter().zip(&self.heights).filter_map(unknown).collect();
        messages.dedup();
        // A chat opens at its end, so that is what is looked at first.
        let rows: Vec<_> = messages.into_iter().rev().map(|message| Arc::clone(&chat.rows[message])).collect();
        let number = self.wanted.fetch_add(1, Ordering::Relaxed) + 1;
        let wanted = Arc::clone(&self.wanted);
        self.crew.request_opt(rows, move |rows| {
            Some((room, measure_all(&rows, room, || wanted.load(Ordering::Relaxed) == number)?))
        });
    }

    /// Takes what has been measured, and says whether there was anything.
    pub fn poll(&mut self) -> bool {
        let (Some((room, known)), Some(chat)) = (self.crew.take(), &self.chat) else { return false };
        let mut at = 0;
        for row in chat.rows.iter() {
            let heights = &mut self.heights[at..at + row.pieces.len()];
            at += heights.len();
            match known.get(&row.revision) {
                Some(known) => heights.copy_from_slice(known),
                None if self.measured_in != room => heights.fill(UNKNOWN),
                None => {}
            }
        }
        self.measured_in = room;
        self.version += 1;
        true
    }

    pub fn is_busy(&self) -> bool {
        self.crew.is_busy()
    }
}

/// A guess for the moment before a height is known. Low on purpose: a list that expects too much
/// leaves a gap, and one that expects too little lays out a row more.
pub fn guess(row: &Row) -> f32 {
    (100.0 + 0.3 * row.text.len() as f32) / row.pieces.len() as f32
}

/// `None` when it stopped being wanted.
fn measure_all(rows: &[Arc<Row>], room: Room, wanted: impl Fn() -> bool + Sync) -> Option<Known> {
    // A batch may start and end in the middle of a message.
    let pieces: Vec<_> = rows.iter().flat_map(|row| (0..row.pieces.len()).map(move |piece| (row, piece))).collect();
    let batches: Vec<_> = pieces.chunks(BATCH).collect();
    let next = AtomicUsize::new(0);
    let work = || {
        let mut heights = Vec::new();
        while wanted() {
            let n = next.fetch_add(1, Ordering::Relaxed);
            let Some(batch) = batches.get(n) else { break };
            heights.push((n, measure(batch, room)));
        }
        heights
    };
    let mut heights = thread::scope(|scope| {
        let crew: Vec<_> = (1..THREADS.min(batches.len())).map(|_| scope.spawn(work)).collect();
        let mut heights = work();
        crew.into_iter().filter_map(|member| member.join().ok()).for_each(|more| heights.extend(more));
        heights
    });
    if !wanted() || heights.len() < batches.len() {
        return None;
    }
    heights.sort_unstable_by_key(|(n, _)| *n);
    let mut heights = heights.into_iter().flat_map(|(_, batch)| batch);
    Some(rows.iter().map(|row| (row.revision, heights.by_ref().take(row.pieces.len()).collect())).collect())
}

/// Pieces laid out where nobody sees them.
struct Page {
    pieces: Vec<(Arc<Row>, usize)>,
    width: f32,
    // Neither the colours nor the day changes a height.
    theme: Theme,
    dates: Dates,
    heights: Rc<RefCell<Vec<f32>>>,
}

/// Lays pieces out as the window would, and says how tall each came out.
fn measure(pieces: &[(&Arc<Row>, usize)], (width, scale): Room) -> Vec<f32> {
    let heights = Rc::new(RefCell::new(vec![0.0; pieces.len()]));
    let page = Page {
        pieces: pieces.iter().map(|(row, piece)| (Arc::clone(row), *piece)).collect(),
        width,
        theme: Theme::new(&[], &[]),
        dates: Dates::new(&Zoned::now(), None, true),
        heights: Rc::clone(&heights),
    };
    // Hardly any of it is in the window, so that hardly any is drawn.
    let window = (width, 1.0);
    let mut spec = AppSpec::without_init("", window, view);
    (spec.fonts, spec.families) = (FONTS, FAMILIES);
    let mut page = spec.with_init(move || page).headless_runtime(window, Env::new(true, scale));
    page.frame(0.0);
    // What was laid out is reported before the next frame.
    page.frame(0.0);
    drop(page);
    heights.take()
}

fn view(page: &Page, _: &mut Cx<Page>) -> El {
    let marks = Marks::default();
    let sight = Sight { theme: &page.theme, dates: &page.dates, width: page.width, marks };
    col().w(page.width).children(page.pieces.iter().enumerate().map(|(n, (said, at))| {
        let heights = Rc::clone(&page.heights);
        piece(said, *at, &Stance::default(), Edits::default(), sight).on_layout_any_exact(
            move |[_, _, _, height], tx| {
                heights.borrow_mut()[n] = height;
                tx.live_only();
            },
        )
    }))
}
