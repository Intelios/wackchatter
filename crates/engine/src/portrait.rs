//! Portraits: a small square for the circle beside a message, and the colours in the picture.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use rune_image::{
    ImageError, ImageLimits, Pixels, downsample_rgba, encode_webp_lossless, probe_raster, raster_rgba_contain,
};
use serde_json::{Value, json};
use wackchatter_story::color::Rgb;
use wackchatter_story::palette::Palette;

/// Enough for the largest circle there is, on a Retina screen.
const SIDE: u32 = 184;
/// Colours are read from a copy this long on its longer side, as in 3.x.
const COLOURS: u32 = 96;

/// Somebody's picture, ready to draw.
#[derive(Clone, Debug)]
pub struct Portrait {
    /// The square.
    pub picture: Pixels,
    pub palette: Option<Palette>,
}

impl Portrait {
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, ImageError> {
        let limits = ImageLimits::new();
        let info = probe_raster(bytes, limits)?;
        let [width, height] = info.upright_size.unwrap_or(info.encoded_size);
        // The shorter side becomes the square's, and nothing is ever made larger.
        let (across, down) = if width <= height { (SIDE, u32::MAX) } else { (u32::MAX, SIDE) };
        let (width, height, pixels) = raster_rgba_contain(bytes, across, down, limits)?;

        // The top of a tall picture, where the face is, and the middle of a wide one.
        let side = width.min(height);
        let left = ((width - side) / 2) as usize * 4;
        let (stride, row) = (width as usize * 4, side as usize * 4);
        let square: Vec<u8> =
            pixels.chunks_exact(stride).take(side as usize).flat_map(|line| &line[left..left + row]).copied().collect();

        let palette = {
            let scale = f64::min(1.0, f64::from(COLOURS) / f64::from(width.max(height)));
            let small = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
            let (w, h) = (small(width), small(height));
            let small = downsample_rgba(width, height, &pixels, w, h)?;
            Palette::of(&small, w as usize, h as usize)
        };
        Ok(Self { picture: Pixels::from_rgba(side, side, square), palette })
    }
}

/// What was in a file, and in which version of it.
type Read = (Option<Stamp>, Option<Arc<Portrait>>);

/// Every portrait read so far. One is read again when its file changes.
#[derive(Debug, Default)]
pub(crate) struct Portraits {
    read: Mutex<HashMap<PathBuf, Read>>,
    kept: Option<Kept>,
}

/// What tells one version of a file from the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    changed: SystemTime,
    size: u64,
}

impl Stamp {
    fn of(path: &Path) -> Option<Self> {
        let file = std::fs::metadata(path).ok()?;
        Some(Self { changed: file.modified().ok()?, size: file.len() })
    }
}

impl Portraits {
    /// `folder` is where to keep squares between runs.
    pub(crate) fn new(folder: Option<PathBuf>) -> Self {
        Self { read: Mutex::default(), kept: folder.map(|folder| Kept { folder }) }
    }

    /// The portrait in this file, if it has been read already. It doesn't look at the disk.
    pub(crate) fn known(&self, path: &Path) -> Option<Arc<Portrait>> {
        self.read.lock().unwrap_or_else(PoisonError::into_inner).get(path)?.1.clone()
    }

    /// The portraits in these files, in the same order. A missing or broken one is `None`: a chat
    /// can be read without its pictures.
    pub(crate) fn get(&self, paths: &[PathBuf]) -> Vec<Option<Arc<Portrait>>> {
        let known = || self.read.lock().unwrap_or_else(PoisonError::into_inner);
        let wanted: Vec<_> = paths.iter().map(|path| (path, Stamp::of(path))).collect();
        let missing: Vec<_> = {
            let known = known();
            wanted.iter().filter(|(path, at)| known.get(*path).is_none_or(|(read, _)| read != at)).collect()
        };
        // A card can be several megabytes, so each gets a thread.
        let read: Vec<_> = std::thread::scope(|threads| {
            let kept = self.kept.as_ref();
            let reading: Vec<_> = missing
                .iter()
                .map(|(path, at)| {
                    threads.spawn(move || {
                        let portrait = at.and_then(|at| read(path, at, kept));
                        ((*path).clone(), (*at, portrait.map(Arc::new)))
                    })
                })
                .collect();
            reading.into_iter().filter_map(|thread| thread.join().ok()).collect()
        });
        let mut known = known();
        known.extend(read);
        paths.iter().map(|path| known.get(path)?.1.clone()).collect()
    }
}

fn read(path: &Path, at: Stamp, kept: Option<&Kept>) -> Option<Portrait> {
    if let Some(portrait) = kept.and_then(|kept| kept.get(path, at)) {
        return Some(portrait);
    }
    let portrait = Portrait::decode(&std::fs::read(path).ok()?).ok()?;
    if let Some(kept) = kept {
        // Without it the next run is a little slower, and that is all.
        let _ = kept.put(path, at, &portrait);
    }
    Some(portrait)
}

/// Squares kept on disk. Decoding a card takes 50 milliseconds or more, and opening a chat waits for
/// it.
///
/// A file is its colours as a line of JSON, then the square as a WebP. Anything odd about one counts
/// as not having it.
#[derive(Debug)]
struct Kept {
    folder: PathBuf,
}

/// Counted up when a square is made differently, so that old ones aren't used.
const MADE: u32 = 3;

impl Kept {
    /// One file for each picture, whichever version of it that is.
    fn file(&self, path: &Path) -> PathBuf {
        // FNV-1a: the same in every version of the app, which the standard library's isn't.
        let hash = path
            .as_os_str()
            .as_encoded_bytes()
            .iter()
            .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3));
        self.folder.join(format!("{hash:016x}"))
    }

    fn stamp(path: &Path, at: Stamp) -> Value {
        let changed = at.changed.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos();
        json!([MADE, path.to_string_lossy(), changed.to_string(), at.size])
    }

    fn get(&self, path: &Path, at: Stamp) -> Option<Portrait> {
        let bytes = std::fs::read(self.file(path)).ok()?;
        let end = bytes.iter().position(|byte| *byte == b'\n')?;
        let about: Value = serde_json::from_slice(&bytes[..end]).ok()?;
        if about.get("of")? != &Self::stamp(path, at) {
            return None;
        }
        let (side, height, pixels) = raster_rgba_contain(&bytes[end + 1..], SIDE, SIDE, ImageLimits::new()).ok()?;
        let colors = |key: &str| -> Option<Vec<Rgb>> { serde_json::from_value(about.get(key)?.clone()).ok() };
        let palette = colors("colors")
            .map(|found| Palette { candidates: colors("candidates").unwrap_or_default(), colors: found });
        (side == height).then(|| Portrait { picture: Pixels::from_rgba(side, side, pixels), palette })
    }

    fn put(&self, path: &Path, at: Stamp, portrait: &Portrait) -> std::io::Result<()> {
        let picture = portrait.picture.with_rgba(encode_webp_lossless).ok_or(std::io::ErrorKind::InvalidData)?;
        let picture = picture.map_err(|error| std::io::Error::other(error.to_string()))?;
        let palette = portrait.palette.as_ref();
        let about = json!({
            "of": Self::stamp(path, at),
            "colors": palette.map(|palette| &palette.colors),
            "candidates": palette.map(|palette| &palette.candidates),
        });
        std::fs::create_dir_all(&self.folder)?;
        let file = self.file(path);
        // Whole or not at all, whoever else is writing it.
        let half = file.with_extension(format!("{}-{:?}", std::process::id(), std::thread::current().id()));
        std::fs::write(&half, [about.to_string().as_bytes(), b"\n", &picture].concat())?;
        std::fs::rename(&half, &file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture whose rows are each one grey, so that a crop shows where it came from.
    fn picture(width: u32, height: u32) -> Vec<u8> {
        let mut pixels = Vec::new();
        for y in 0..height {
            for _ in 0..width {
                let grey = (y * 255 / height) as u8;
                pixels.extend([grey, grey, grey, 255]);
            }
        }
        rune_image::encode_png_rgba8(width, height, &pixels).unwrap()
    }

    #[test]
    fn a_tall_picture_keeps_its_top() {
        let portrait = Portrait::decode(&picture(320, 640)).unwrap().picture;
        assert_eq!(portrait.size(), (SIDE, SIDE));
        // Scaled to be twice as tall as that, so the last row is half the way down.
        let greys = portrait.rgba();
        let (first, last) = (greys[0], greys[greys.len() - 4]);
        assert!(first <= 1 && (125..=128).contains(&last), "{first} to {last}");
    }

    #[test]
    fn a_small_or_wide_picture_isnt_stretched() {
        assert_eq!(Portrait::decode(&picture(50, 80)).unwrap().picture.size(), (50, 50));
        assert_eq!(Portrait::decode(&picture(800, 200)).unwrap().picture.size(), (SIDE, SIDE));
        assert!(Portrait::decode(b"not a picture").is_err());
    }

    #[test]
    fn a_changed_file_is_read_again() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.png");
        let portraits = Portraits::default();
        assert!(portraits.get(std::slice::from_ref(&path))[0].is_none());
        std::fs::write(&path, picture(20, 20)).unwrap();
        let first = portraits.get(std::slice::from_ref(&path));
        let again = portraits.get(std::slice::from_ref(&path));
        assert!(Arc::ptr_eq(first[0].as_ref().unwrap(), again[0].as_ref().unwrap()));
        std::fs::write(&path, picture(30, 30)).unwrap();
        std::fs::File::open(&path)
            .unwrap()
            .set_modified(SystemTime::now() + std::time::Duration::from_secs(9))
            .unwrap();
        assert_eq!(portraits.get(&[path])[0].as_ref().unwrap().picture.size(), (30, 30));
    }

    #[test]
    fn squares_are_kept_between_runs() {
        let parts = |portrait: &Portrait| (portrait.picture.rgba(), portrait.palette.clone());
        let folder = tempfile::tempdir().unwrap();
        let (path, cache) = (folder.path().join("a.png"), folder.path().join("cache"));
        let colourful: Vec<u8> =
            (0..60 * 90).flat_map(|i| if i % 90 < 40 { [200, 40, 60, 255] } else { [30, 60, 160, 255] }).collect();
        std::fs::write(&path, rune_image::encode_png_rgba8(60, 90, &colourful).unwrap()).unwrap();
        let first = Portraits::new(Some(cache.clone())).get(std::slice::from_ref(&path)).remove(0).unwrap();
        assert!(first.palette.is_some());

        let (at, kept) = (Stamp::of(&path).unwrap(), Kept { folder: cache.clone() });
        assert_eq!(parts(&kept.get(&path, at).unwrap()), parts(&first));
        assert!(kept.get(&path, Stamp { size: 1, ..at }).is_none(), "the picture changed");
        std::fs::write(kept.file(&path), "damaged").unwrap();
        assert_eq!(parts(Portraits::new(Some(cache)).get(&[path])[0].as_ref().unwrap()), parts(&first), "made again");
    }
}
