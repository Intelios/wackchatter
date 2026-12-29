//! Writing a zip, as far as a backup needs one: any number of files of any size, in the format every
//! system opens by itself.

use std::io::{self, Read, Seek, SeekFrom, Write};

use flate2::read::DeflateEncoder;
use flate2::{Compression, Crc};
use jiff::Timestamp;
use jiff::tz::TimeZone;

/// The names are UTF-8.
const FLAGS: u16 = 1 << 11;
/// Version 4.5 of the format, which has room for large files.
const VERSION: u16 = 45;
/// Written on Unix, whose permissions come with the files.
const UNIX: u16 = 3 << 8;

/// What is said about a file, before it and once more at the end.
struct Entry {
    name: String,
    deflated: bool,
    /// The time and the day.
    when: [u16; 2],
    sum: u32,
    packed: u64,
    size: u64,
    /// Where it begins.
    at: u64,
    mode: u32,
    /// Its sizes are written where any number fits.
    large: bool,
}

pub(crate) struct Zip<W> {
    to: W,
    entries: Vec<Entry>,
    /// From here on a number doesn't fit the format's first form.
    limit: u64,
}

/// Adds up what goes through.
struct Through<R> {
    from: R,
    sum: Crc,
    size: u64,
}

impl<R: Read> Read for Through<R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let read = self.from.read(into)?;
        self.sum.update(&into[..read]);
        self.size += read as u64;
        Ok(read)
    }
}

/// A moment as DOS wrote it: local, to two seconds, and never before 1980.
fn dos(modified: i64) -> [u16; 2] {
    let at = Timestamp::from_millisecond(modified).unwrap_or_default().to_zoned(TimeZone::system()).datetime();
    let part = |n: i8| u16::from(n.unsigned_abs());
    let day = (part(at.month()) << 5) | part(at.day());
    match u16::try_from(at.year() - 1980) {
        Ok(year) => [(part(at.hour()) << 11) | (part(at.minute()) << 5) | (part(at.second()) / 2), (year << 9) | day],
        Err(_) => [0, (1 << 5) | 1],
    }
}

/// A number in the format's first form. One that doesn't fit says so.
fn small(number: u64) -> [u8; 4] {
    u32::try_from(number).unwrap_or(u32::MAX).to_le_bytes()
}

fn short(number: usize) -> [u8; 2] {
    u16::try_from(number).unwrap_or(u16::MAX).to_le_bytes()
}

/// The numbers that didn't fit, in the order they would have had.
fn beside(numbers: &[u64]) -> Vec<u8> {
    if numbers.is_empty() {
        return Vec::new();
    }
    let numbers: Vec<u8> = numbers.iter().flat_map(|number| number.to_le_bytes()).collect();
    [&1u16.to_le_bytes()[..], &short(numbers.len()), &numbers].concat()
}

impl Entry {
    /// What both places say about it.
    fn middle(&self, [packed, size]: [u64; 2], beside: usize) -> Vec<u8> {
        [
            &VERSION.to_le_bytes()[..],
            &FLAGS.to_le_bytes(),
            &(if self.deflated { 8u16 } else { 0 }).to_le_bytes(),
            &self.when[0].to_le_bytes(),
            &self.when[1].to_le_bytes(),
            &self.sum.to_le_bytes(),
            &small(packed),
            &small(size),
            &short(self.name.len()),
            &short(beside),
        ]
        .concat()
    }

    fn head(&self) -> Vec<u8> {
        let (sizes, more) = if self.large {
            ([u64::MAX; 2], beside(&[self.size, self.packed]))
        } else {
            ([self.packed, self.size], Vec::new())
        };
        [&b"PK\x03\x04"[..], &self.middle(sizes, more.len()), self.name.as_bytes(), &more].concat()
    }

    /// The same for the list at the end.
    fn line(&self, limit: u64) -> Vec<u8> {
        let far = self.at >= limit;
        let mut numbers = if self.large { vec![self.size, self.packed] } else { Vec::new() };
        numbers.extend(far.then_some(self.at));
        let more = beside(&numbers);
        let sizes = if self.large { [u64::MAX; 2] } else { [self.packed, self.size] };
        [
            &b"PK\x01\x02"[..],
            &(UNIX | VERSION).to_le_bytes(),
            &self.middle(sizes, more.len()),
            // No remark, the one disk there is, and nothing to say about what is in it.
            &[0; 6],
            &(self.mode << 16).to_le_bytes(),
            &small(if far { u64::MAX } else { self.at }),
            self.name.as_bytes(),
            &more,
        ]
        .concat()
    }
}

impl<W: Write + Seek> Zip<W> {
    pub fn new(to: W) -> Self {
        Self { to, entries: Vec::new(), limit: u64::from(u32::MAX) }
    }

    /// Puts a file in. `size` is how large it is expected to be, and `modified` is in milliseconds
    /// since 1970. A picture is packed already and goes in as it is.
    pub fn file(&mut self, name: String, from: impl Read, size: u64, modified: i64, mode: u32) -> io::Result<()> {
        const PACKED: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "zip"];
        let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending);
        let deflated = !PACKED.iter().any(|kind| kind.eq_ignore_ascii_case(ending));
        // It can turn out a little larger than expected: packing doesn't always make things smaller.
        let large = size >= self.limit / 2;
        let at = self.to.stream_position()?;
        let mut entry = Entry { name, deflated, when: dos(modified), sum: 0, packed: 0, size: 0, at, mode, large };
        self.to.write_all(&entry.head())?;
        let begins = self.to.stream_position()?;
        let mut from = Through { from, sum: Crc::new(), size: 0 };
        if deflated {
            io::copy(&mut DeflateEncoder::new(&mut from, Compression::default()), &mut self.to)?;
        } else {
            io::copy(&mut from, &mut self.to)?;
        }
        let ends = self.to.stream_position()?;
        (entry.sum, entry.size, entry.packed) = (from.sum.sum(), from.size, ends - begins);
        if !large && entry.size.max(entry.packed) >= self.limit {
            return Err(io::Error::other("a file grew while it was read"));
        }
        // What nobody knew before goes where there was room left for it.
        self.to.seek(SeekFrom::Start(at))?;
        self.to.write_all(&entry.head())?;
        self.to.seek(SeekFrom::Start(ends))?;
        self.entries.push(entry);
        Ok(())
    }

    /// Writes the list of what is in it, without which it is no zip.
    pub fn finish(mut self) -> io::Result<W> {
        let begins = self.to.stream_position()?;
        for entry in &self.entries {
            self.to.write_all(&entry.line(self.limit))?;
        }
        let ends = self.to.stream_position()?;
        let (count, size) = (self.entries.len(), ends - begins);
        let many = count >= usize::from(u16::MAX);
        if many || ends >= self.limit {
            let numbers = [count as u64, count as u64, size, begins].map(u64::to_le_bytes).concat();
            // How long this is, without what came before the length itself.
            self.to.write_all(&[&b"PK\x06\x06"[..], &44u64.to_le_bytes()].concat())?;
            self.to.write_all(&[(UNIX | VERSION).to_le_bytes(), VERSION.to_le_bytes()].concat())?;
            self.to.write_all(&[0; 8])?;
            self.to.write_all(&numbers)?;
            self.to.write_all(&[&b"PK\x06\x07"[..], &[0; 4], &ends.to_le_bytes(), &1u32.to_le_bytes()].concat())?;
        }
        let far = begins >= self.limit;
        let end = [
            &b"PK\x05\x06"[..],
            &[0; 4],
            &short(count),
            &short(count),
            &small(size),
            &small(if far { u64::MAX } else { begins }),
            &[0; 2],
        ];
        self.to.write_all(&end.concat())?;
        self.to.flush()?;
        Ok(self.to)
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::process::Command;

    use super::*;

    /// The system's own unzip has the last word on what is a zip.
    #[test]
    fn it_opens_as_every_other_zip_does() {
        let folder = tempfile::tempdir().unwrap();
        let long = "The bell rang once. ".repeat(500);
        let noise: Vec<u8> = (0..5000u32).map(|n| (n.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        // Once as it is, and once with everything written as if it were too large.
        for limit in [u64::from(u32::MAX), 1] {
            let path = folder.path().join(format!("{limit}.zip"));
            let mut zip = Zip { limit, ..Zip::new(File::create(&path).unwrap()) };
            let all: [(&str, &[u8]); 4] =
                [("a/words.txt", long.as_bytes()), ("a/灯台 — ü.png", &noise), ("a/noise", &noise), ("a/none", b"")];
            for (name, bytes) in all {
                let size = if limit == 1 { u64::MAX } else { bytes.len() as u64 };
                zip.file(name.into(), bytes, size, 1_798_000_000_000, 0o100_600).unwrap();
            }
            zip.finish().unwrap();
            assert!(std::fs::metadata(&path).unwrap().len() < 12_000 + 5000, "the words were packed");
            let into = folder.path().join(format!("out {limit}"));
            let unzip = Command::new("unzip").arg("-q").arg(&path).arg("-d").arg(&into).output().unwrap();
            assert!(unzip.status.success(), "{}", String::from_utf8_lossy(&unzip.stderr));
            for (name, bytes) in all {
                assert!(std::fs::read(into.join(name)).is_ok_and(|read| read == bytes), "{name}");
            }
            #[cfg(target_os = "macos")]
            {
                let into = folder.path().join(format!("finder {limit}"));
                let ditto = Command::new("ditto").args(["-x", "-k"]).arg(&path).arg(&into).output().unwrap();
                assert!(ditto.status.success(), "{}", String::from_utf8_lossy(&ditto.stderr));
                assert_eq!(std::fs::read(into.join("a/words.txt")).unwrap(), long.as_bytes());
            }
        }
    }
}
