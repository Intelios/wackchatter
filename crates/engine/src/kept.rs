//! Pictures kept on disk between runs. Decoding a card takes 50 milliseconds or more, and whoever
//! looks at one shouldn't wait for it twice.
//!
//! A file is a line of JSON about the picture, then the picture as a WebP. Anything odd about one
//! counts as not having it.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rune_image::{ImageLimits, Pixels, encode_webp_lossless, raster_rgba_contain};
use serde_json::{Map, Value, json};

/// Counted up when something is made differently, so that old ones aren't used.
const MADE: u32 = 3;

/// What tells one version of a file from the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    changed: SystemTime,
    size: u64,
}

impl Stamp {
    pub fn of(path: &Path) -> Option<Self> {
        let file = std::fs::metadata(path).ok()?;
        Some(Self { changed: file.modified().ok()?, size: file.len() })
    }

    fn write(self, path: &Path) -> Value {
        let changed = self.changed.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos();
        json!([MADE, path.to_string_lossy(), changed.to_string(), self.size])
    }
}

/// A folder of them, with one for each picture they were made from.
#[derive(Debug)]
pub(crate) struct Kept(pub PathBuf);

impl Kept {
    /// One file for each picture, whichever version of it that is.
    pub fn file(&self, path: &Path) -> PathBuf {
        // FNV-1a: the same in every version of the app, which the standard library's isn't.
        let hash = path
            .as_os_str()
            .as_encoded_bytes()
            .iter()
            .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3));
        self.0.join(format!("{hash:016x}"))
    }

    /// What was made from this version of a picture, and what was written about it.
    pub fn get(&self, path: &Path, at: Stamp) -> Option<(Map<String, Value>, Pixels)> {
        let bytes = std::fs::read(self.file(path)).ok()?;
        let end = bytes.iter().position(|byte| *byte == b'\n')?;
        let about: Map<String, Value> = serde_json::from_slice(&bytes[..end]).ok()?;
        if about.get("of")? != &at.write(path) {
            return None;
        }
        let (across, down, pixels) =
            raster_rgba_contain(&bytes[end + 1..], u32::MAX, u32::MAX, ImageLimits::new()).ok()?;
        Some((about, Pixels::from_rgba(across, down, pixels)))
    }

    pub fn put(&self, path: &Path, at: Stamp, mut about: Map<String, Value>, picture: &Pixels) -> std::io::Result<()> {
        let picture = picture.with_rgba(encode_webp_lossless).ok_or(std::io::ErrorKind::InvalidData)?;
        let picture = picture.map_err(|error| std::io::Error::other(error.to_string()))?;
        about.insert("of".into(), at.write(path));
        std::fs::create_dir_all(&self.0)?;
        let file = self.file(path);
        // Whole or not at all, whoever else is writing it.
        let half = file.with_extension(format!("{}-{:?}", std::process::id(), std::thread::current().id()));
        std::fs::write(&half, [Value::Object(about).to_string().as_bytes(), b"\n", &picture].concat())?;
        std::fs::rename(&half, &file)
    }
}
