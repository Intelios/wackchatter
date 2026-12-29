//! The pictures on cards, cut to the size they are seen at.
//!
//! A card is several megabytes and ten times that once it is a picture, and most of a library is
//! never on screen. So one is read when somebody could see it, on threads of its own. The window
//! asks while it draws, makes do with what there is, and is woken when there is more.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use rune_image::{ImageError, ImageLimits, Pixels, raster_rgba_contain};
use serde_json::{Map, Value, json};

use crate::background::built_in;
use crate::kept::{Kept, Stamp};
use crate::portrait::size;

/// How many bytes of them are held on to: Home, and several screens of a list.
const ROOM: usize = 64 << 20;
/// Whoever goes through a long list quickly leaves this many behind to be read, and no more.
const WAITING: usize = 24;
/// Each of them can need a hundred megabytes for a moment.
const HANDS: usize = 4;

/// The part of a picture that is seen somewhere, and how large.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Cut {
    /// In dots of a Retina screen.
    across: u32,
    /// Without it, all of the picture is wanted.
    down: Option<u32>,
    /// How far down it is cut, in thousandths of what doesn't fit.
    at: u32,
    /// It is behind somebody's name in a list. A list is full of them, so they are kept between runs.
    strip: bool,
}

/// How much is left of a strip along the way, from where the name is to the other end.
const FADE: [(f32, f32); 3] = [(0.08, 0.0), (0.4, 0.35), (0.92, 1.0)];

impl Cut {
    /// What fills a place of this size, in points. `at` is how far down that is, in percent of what
    /// is left over.
    pub fn of([across, down]: [f32; 2], at: f64) -> Self {
        let dots = |points: f32| (points * 2.0).round() as u32;
        Self { across: dots(across), down: Some(dots(down)), at: (at * 10.0).round() as u32, strip: false }
    }

    /// The same for what is behind a name, which nothing is left of where the name begins. Fading it
    /// here costs nothing later, and a mask would be another layer for every row there is.
    pub fn strip(room: [f32; 2], at: f64) -> Self {
        Self { strip: true, ..Self::of(room, at) }
    }

    /// All of it, this many points wide.
    pub fn whole(across: f32) -> Self {
        Self { down: None, ..Self::of([across, 0.0], 0.0) }
    }

    fn write(self) -> Value {
        json!([self.across, self.down, self.at])
    }

    fn make(self, bytes: &[u8]) -> Result<Pixels, ImageError> {
        let limits = ImageLimits::new();
        let [width, height] = size(bytes)?;
        let Some(down) = self.down else {
            let (width, height, pixels) = raster_rgba_contain(bytes, self.across, u32::MAX, limits)?;
            return Ok(Pixels::from_rgba(width, height, pixels));
        };
        // As small as it can be and still fill the place.
        let is_wide = u64::from(width) * u64::from(down) > u64::from(height) * u64::from(self.across);
        let (most_across, most_down) = if is_wide { (u32::MAX, down) } else { (self.across, u32::MAX) };
        let (width, height, pixels) = raster_rgba_contain(bytes, most_across, most_down, limits)?;
        // Nothing is ever made larger, so what is cut from a small picture is small, and has the same
        // shape.
        let fits = f64::min(f64::from(width) / f64::from(self.across), f64::from(height) / f64::from(down)).min(1.0);
        let part = |all: u32, most: u32| ((f64::from(all) * fits).round() as u32).clamp(1, most);
        let (across, down) = (part(self.across, width), part(down, height));
        let left = ((width - across) / 2) as usize * 4;
        let top = (f64::from(height - down) * f64::from(self.at.min(1_000)) / 1_000.0).round() as usize;
        let (stride, row) = (width as usize * 4, across as usize * 4);
        let lines = pixels.chunks_exact(stride).skip(top).take(down as usize);
        let mut cut: Vec<u8> = lines.flat_map(|line| &line[left..left + row]).copied().collect();
        if self.strip {
            let left: Vec<f32> = (0..across).map(|x| fade((x as f32 + 0.5) / across as f32)).collect();
            for (n, dot) in cut.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                dot[3] = (f32::from(dot[3]) * left[n % across as usize]).round() as u8;
            }
        }
        Ok(Pixels::from_rgba(across, down, cut))
    }
}

/// How much of a strip is left this far along it.
fn fade(at: f32) -> f32 {
    let before = FADE.iter().rposition(|(from, _)| at >= *from);
    match before.map(|n| (FADE[n], FADE.get(n + 1))) {
        None => FADE[0].1,
        Some((last, None)) => last.1,
        Some(((from, less), Some((to, more)))) => less + (more - less) * (at - from) / (to - from),
    }
}

/// Which picture, which version of it, and which part.
type Key = (PathBuf, Option<i64>, Cut);

enum Made {
    Coming,
    /// It can't be read, or there is nothing to see on it.
    Nothing,
    Picture(Pixels),
}

#[derive(Default)]
struct State {
    /// Every one that was asked for, and when that was last.
    cuts: HashMap<Key, (Made, u64)>,
    /// The ones nobody has begun with. The last one is wanted most.
    wanted: Vec<Key>,
    threads: Vec<JoinHandle<()>>,
    /// How many of the threads aren't about to end.
    working: usize,
    asked: u64,
    made: u64,
}

pub struct Pictures {
    state: Mutex<State>,
    kept: Option<Kept>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Pictures {
    pub(crate) fn new(folder: Option<PathBuf>, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self { state: Mutex::default(), kept: folder.map(Kept), wake }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A part of the picture in this file, last changed at that time. `None` until it was read, and
    /// for one that can't be.
    pub fn get(self: &Arc<Self>, path: &Path, changed: Option<i64>, cut: Cut) -> Option<Pixels> {
        let key = (path.to_owned(), changed, cut);
        let mut state = self.state();
        state.asked += 1;
        let now = state.asked;
        if let Some((made, asked)) = state.cuts.get_mut(&key) {
            *asked = now;
            return if let Made::Picture(picture) = made { Some(picture.clone()) } else { None };
        }
        state.cuts.insert(key.clone(), (Made::Coming, now));
        state.wanted.push(key);
        if state.wanted.len() > WAITING {
            let passed = state.wanted.remove(0);
            state.cuts.remove(&passed);
        }
        if state.working < HANDS {
            let this = Arc::clone(self);
            state.threads.retain(|thread| !thread.is_finished());
            if let Ok(thread) = std::thread::Builder::new().name("pictures".into()).spawn(move || this.work()) {
                state.threads.push(thread);
                state.working += 1;
            }
        }
        None
    }

    /// A picture is in this version of a file now, and still the same. Whoever hasn't heard of that yet
    /// finds it where it was.
    pub(crate) fn also(&self, from: (&Path, Option<i64>), to: (&Path, Option<i64>)) {
        let mut state = self.state();
        let cuts: Vec<_> = (state.cuts.iter())
            .filter(|((path, changed, _), _)| (&**path, *changed) == from)
            .filter_map(|((.., cut), (made, asked))| match made {
                Made::Picture(picture) => Some((*cut, picture.clone(), *asked)),
                _ => None,
            })
            .collect();
        for (cut, picture, asked) in cuts {
            state.cuts.entry((to.0.to_owned(), to.1, cut)).or_insert((Made::Picture(picture), asked));
        }
    }

    /// How many have been read so far. Once it is another number, there is more to see.
    pub fn made(&self) -> u64 {
        self.state().made
    }

    /// Whether any is still being read.
    pub fn is_busy(&self) -> bool {
        self.state().working > 0
    }

    /// Reads what is wanted until nothing is.
    fn work(&self) {
        loop {
            let key = {
                let mut state = self.state();
                let Some(key) = state.wanted.pop() else {
                    state.working -= 1;
                    return;
                };
                key
            };
            let (picture, keep) = read(&key, self.kept.as_ref());
            let made = picture.clone().map_or(Made::Nothing, Made::Picture);
            {
                let mut state = self.state();
                state.made += 1;
                let asked = state.cuts.get(&key).map_or(state.asked, |(_, asked)| *asked);
                state.cuts.insert(key, (made, asked));
                state.make_room();
            }
            (self.wake)();
            // Nobody waits for this. Without it the next run is a little slower, and that is all.
            if let (Some(keep), Some(picture)) = (keep, picture) {
                keep(&picture);
            }
        }
    }

    /// Reads no more, and waits for what was begun.
    pub(crate) fn stop(&self) {
        let threads = {
            let mut state = self.state();
            for key in std::mem::take(&mut state.wanted) {
                state.cuts.remove(&key);
            }
            std::mem::take(&mut state.threads)
        };
        for thread in threads {
            let _ = thread.join();
        }
    }
}

impl State {
    /// Lets go of those nobody has looked at for longest.
    fn make_room(&mut self) {
        let size = |made: &Made| match made {
            Made::Picture(picture) => {
                let (across, down) = picture.size();
                across as usize * down as usize * 4
            }
            _ => 0,
        };
        let mut all: usize = self.cuts.values().map(|(made, _)| size(made)).sum();
        while all > ROOM {
            let there = self.cuts.iter().filter(|(_, (made, _))| size(made) > 0);
            let Some(oldest) = there.min_by_key(|(_, (_, asked))| *asked).map(|(key, _)| key.clone()) else { return };
            if let Some((made, _)) = self.cuts.remove(&oldest) {
                all -= size(&made);
            }
        }
    }
}

/// Writes a picture down for the next run.
type Keeping<'a> = Box<dyn FnOnce(&Pixels) + 'a>;

fn read<'a>((path, _, cut): &Key, kept: Option<&'a Kept>) -> (Option<Pixels>, Option<Keeping<'a>>) {
    // A background that comes with the app is in the app, and never on the disk.
    if let Some(bytes) = path.to_str().and_then(built_in) {
        return (cut.make(bytes).ok(), None);
    }
    let Some(at) = Stamp::of(path) else { return (None, None) };
    let kept = kept.filter(|_| cut.strip);
    if let Some((about, picture)) = kept.and_then(|kept| kept.get(path, at))
        && about.get("cut") == Some(&cut.write())
    {
        return (Some(picture), None);
    }
    let picture = std::fs::read(path).ok().and_then(|bytes| cut.make(&bytes).ok());
    let (path, cut) = (path.clone(), cut.write());
    let keep = kept.map(|kept| {
        let keep = move |picture: &Pixels| {
            let _ = kept.put(&path, at, Map::from_iter([("cut".to_owned(), cut)]), picture);
        };
        Box::new(keep) as Keeping<'a>
    });
    (picture, keep)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use super::*;

    /// A picture whose rows are each one grey, and which is lighter to the right.
    fn picture(width: u32, height: u32) -> Vec<u8> {
        let grey = |x: u32, y: u32| (y * 200 / height + x * 50 / width) as u8;
        let dots = (0..height).flat_map(|y| (0..width).flat_map(move |x| [grey(x, y), 0, 0, 255]));
        rune_image::encode_png_rgba8(width, height, &dots.collect::<Vec<u8>>()).unwrap()
    }

    #[test]
    fn a_strip_is_cut_where_somebody_says() {
        let bytes = picture(400, 800);
        let row = |at: f64| {
            let strip = Cut::of([100.0, 20.0], at).make(&bytes).unwrap();
            assert_eq!(strip.size(), (200, 40));
            i32::from(strip.rgba()[100 * 4]) - 25
        };
        // It is 400 dots high at that width, and 360 of them don't fit.
        assert!([row(0.0), row(50.0), row(100.0)].iter().zip([0, 90, 180]).all(|(is, was)| (is - was).abs() <= 2));

        let wide = Cut::of([20.0, 40.0], 15.0).make(&picture(900, 100)).unwrap();
        assert_eq!(wide.size(), (40, 80));
        assert!((i32::from(wide.rgba()[0]) - 24).abs() <= 2, "out of the middle");
        assert_eq!(Cut::of([100.0, 20.0], 20.0).make(&picture(50, 80)).unwrap().size(), (50, 10));
        assert_eq!(Cut::whole(100.0).make(&bytes).unwrap().size(), (200, 400));
        assert!(Cut::whole(100.0).make(&picture(1, 1)).is_err());

        // Behind a name it fades out.
        let strip = Cut::strip([100.0, 20.0], 20.0).make(&bytes).unwrap();
        let left = |x: usize| strip.rgba()[(200 * 7 + x) * 4 + 3];
        assert_eq!([left(0), left(15), left(80), left(184), left(199)], [0, 0, 90, 255, 255]);
        assert!((44..=46).contains(&left(48)), "{}", left(48));
    }

    #[test]
    fn they_come_when_somebody_asks() {
        let folder = tempfile::tempdir().unwrap();
        let (path, cache) = (folder.path().join("a.png"), folder.path().join("cache"));
        std::fs::write(&path, picture(40, 80)).unwrap();
        let (wake, woken) = channel();
        let woken = || woken.recv_timeout(Duration::from_secs(20)).unwrap();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || _ = wake.send(()));
        let pictures = Arc::new(Pictures::new(Some(cache.clone()), Arc::clone(&wake)));
        let strip = Cut::strip([10.0, 5.0], 20.0);
        assert!(pictures.get(&path, Some(1), strip).is_none());
        woken();
        assert_eq!((pictures.made(), pictures.get(&path, Some(1), strip).unwrap().size()), (1, (20, 10)));
        assert!(pictures.get(&folder.path().join("b.png"), None, strip).is_none());
        woken();
        assert!(pictures.get(&folder.path().join("b.png"), None, strip).is_none(), "nobody waits for it");
        pictures.stop();
        assert_eq!((pictures.made(), pictures.is_busy()), (2, false));

        // The next run has it already, and one that is cut elsewhere is made anew.
        let kept = || std::fs::read(Kept(cache.clone()).file(&path)).unwrap();
        let first = kept();
        let pictures = Arc::new(Pictures::new(Some(cache.clone()), wake));
        pictures.get(&path, Some(1), strip);
        woken();
        assert!(pictures.get(&path, Some(1), strip).is_some() && kept() == first);
        pictures.get(&path, Some(1), Cut::strip([10.0, 5.0], 90.0));
        woken();
        pictures.stop();
        assert_ne!(kept(), first);
    }

    #[test]
    fn there_is_only_so_much_room() {
        let mut state = State::default();
        let large = || Made::Picture(Pixels::from_rgba(1024, 1024, vec![0; 4 << 20]));
        for n in 0..20_u64 {
            state.cuts.insert((PathBuf::from(n.to_string()), None, Cut::whole(1.0)), (large(), 100 - n));
        }
        state.make_room();
        let mut left: Vec<String> = state.cuts.keys().map(|(path, ..)| path.display().to_string()).collect();
        left.sort();
        let mut newest: Vec<String> = (0..16).map(|n| n.to_string()).collect();
        newest.sort();
        assert_eq!(left, newest);
    }
}
