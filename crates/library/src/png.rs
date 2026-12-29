//! Just enough of the PNG format to carry a character card.
//!
//! A card is text tucked into its portrait: a `tEXt` chunk named `chara`, and another named `ccv3`
//! for the newer format, each holding the card's JSON in base64. The picture itself is never
//! touched, so no image library is involved.

use std::io::{self, Read, Seek, SeekFrom};

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
/// More text than any card has, and little enough to hold. A damaged length stops here.
const LARGEST_TEXT: u64 = 256 * 1024 * 1024;

/// Whether these are the bytes of a PNG, whatever its file is called.
pub(crate) fn is_png(bytes: &[u8]) -> bool {
    bytes.starts_with(&SIGNATURE)
}

/// A number that stays the same as long as the picture does, whatever card is in it.
pub fn fingerprint(png: &[u8]) -> u32 {
    let mut rest = png.strip_prefix(&SIGNATURE).unwrap_or_default();
    let mut print = 0_u32;
    while let Some((size, _)) = rest.split_first_chunk::<4>() {
        let Some(whole) = rest.get(..(u32::from_be_bytes(*size) as usize).saturating_add(12)) else { break };
        if let Some(sum) = whole.last_chunk::<4>().filter(|_| &whole[4..8] == b"IDAT") {
            // Each piece of the picture has a checksum of its own already.
            print = print.rotate_left(5) ^ u32::from_be_bytes(*sum);
        }
        rest = &rest[whole.len()..];
    }
    print
}

/// Reads the card in a PNG, stepping over the picture. The newer format wins when both are there.
pub fn read_card(file: &mut (impl Read + Seek)) -> io::Result<Option<String>> {
    let mut signature = [0; 8];
    file.read_exact(&mut signature)?;
    if signature != SIGNATURE {
        return Err(damaged("it isn't a PNG picture"));
    }
    let length = {
        let here = file.stream_position()?;
        let end = file.seek(SeekFrom::End(0))?;
        file.seek(SeekFrom::Start(here))?;
        end
    };

    let mut older = None;
    loop {
        let mut header = [0; 8];
        match file.read_exact(&mut header) {
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => break,
            other => other?,
        }
        let size = u64::from(u32::from_be_bytes([header[0], header[1], header[2], header[3]]));
        // The checksum isn't looked at. A card with a stale one still reads, and turning it away
        // would lose somebody's character.
        let next = file.stream_position()? + size + 4;
        if next > length {
            return Err(damaged("it ends in the middle"));
        }
        match &header[4..] {
            b"IEND" => break,
            b"tEXt" if size <= LARGEST_TEXT => {
                let mut data = vec![0; usize::try_from(size).unwrap_or(0)];
                file.read_exact(&mut data)?;
                if let Some((keyword, text)) = split_text(&data) {
                    if keyword.eq_ignore_ascii_case(b"ccv3") {
                        return card_text(text).map(Some);
                    }
                    if keyword.eq_ignore_ascii_case(b"chara") && older.is_none() {
                        older = Some(text.to_vec());
                    }
                }
            }
            _ => {}
        }
        file.seek(SeekFrom::Start(next))?;
    }
    older.map(|text| card_text(&text)).transpose()
}

/// Puts a card into a PNG in place of any it had, in both formats.
pub fn write_card(png: &[u8], v2: &str, v3: &str) -> io::Result<Vec<u8>> {
    let body = png.strip_prefix(&SIGNATURE).ok_or_else(|| damaged("it isn't a PNG picture"))?;
    let mut out = Vec::with_capacity(png.len() + (v2.len() + v3.len()) * 4 / 3 + 64);
    out.extend(SIGNATURE);

    let mut rest = body;
    let mut written = false;
    while !rest.is_empty() {
        let size = rest.first_chunk::<4>().map(|size| u32::from_be_bytes(*size) as usize);
        let whole = size.and_then(|size| rest.get(..size + 12)).ok_or_else(|| damaged("it ends in the middle"))?;
        let (kind, data) = (&whole[4..8], &whole[8..whole.len() - 4]);
        if kind == b"IEND" && !written {
            write_chunk(&mut out, *b"tEXt", &text_chunk(b"chara", v2));
            write_chunk(&mut out, *b"tEXt", &text_chunk(b"ccv3", v3));
            written = true;
        }
        let card = kind == b"tEXt"
            && split_text(data).is_some_and(|(keyword, _)| {
                keyword.eq_ignore_ascii_case(b"chara") || keyword.eq_ignore_ascii_case(b"ccv3")
            });
        if !card {
            out.extend(whole);
        }
        rest = if kind == b"IEND" { &[] } else { &rest[whole.len()..] };
    }
    if written { Ok(out) } else { Err(damaged("it ends in the middle")) }
}

/// A single dot that nobody sees, for a card without a picture.
pub(crate) fn dot() -> Vec<u8> {
    picture(1, 1, |_, _| [0; 4])
}

/// A plain picture, unsqueezed: big for what it shows, and made without an image library. A pixel is
/// red, green and blue, and how solid it is when there is a fourth. For the made-up portraits in
/// [`sample`](crate::sample).
pub(crate) fn picture<const N: usize>(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; N]) -> Vec<u8> {
    let mut raw = Vec::with_capacity((width as usize * N + 1) * height as usize);
    for y in 0..height {
        raw.push(0);
        (0..width).for_each(|x| raw.extend(pixel(x, y)));
    }
    let mut data = vec![0x78, 0x01];
    let mut blocks = raw.chunks(0xffff).peekable();
    while let Some(block) = blocks.next() {
        let size = u16::try_from(block.len()).unwrap_or(u16::MAX);
        data.push(u8::from(blocks.peek().is_none()));
        data.extend(size.to_le_bytes());
        data.extend((!size).to_le_bytes());
        data.extend(block);
    }
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), byte| {
        let a = (a + u32::from(*byte)) % 65521;
        (a, (b + a) % 65521)
    });
    data.extend((b << 16 | a).to_be_bytes());

    let mut out = SIGNATURE.to_vec();
    let mut header = Vec::new();
    header.extend(width.to_be_bytes());
    header.extend(height.to_be_bytes());
    // Eight bits a channel, and colour with transparency or without it.
    header.extend([8, if N == 4 { 6 } else { 2 }, 0, 0, 0]);
    write_chunk(&mut out, *b"IHDR", &header);
    write_chunk(&mut out, *b"IDAT", &data);
    write_chunk(&mut out, *b"IEND", &[]);
    out
}

fn damaged(why: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

fn split_text(data: &[u8]) -> Option<(&[u8], &[u8])> {
    let end = data.iter().position(|byte| *byte == 0)?;
    Some((&data[..end], &data[end + 1..]))
}

fn text_chunk(keyword: &[u8], card: &str) -> Vec<u8> {
    let mut data = keyword.to_vec();
    data.push(0);
    data.extend(to_base64(card.as_bytes()));
    data
}

fn write_chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
    out.extend(u32::try_from(data.len()).unwrap_or(u32::MAX).to_be_bytes());
    let start = out.len();
    out.extend(kind);
    out.extend(data);
    let sum = crc32(&out[start..]);
    out.extend(sum.to_be_bytes());
}

fn crc32(bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut n = 0;
        while n < 256 {
            let mut c = n as u32;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
                k += 1;
            }
            table[n] = c;
            n += 1;
        }
        table
    };
    !bytes.iter().fold(!0, |crc, byte| TABLE[((crc ^ u32::from(*byte)) & 0xff) as usize] ^ (crc >> 8))
}

fn card_text(base64: &[u8]) -> io::Result<String> {
    String::from_utf8(from_base64(base64)).map_err(|_| damaged("its card isn't readable text"))
}

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn to_base64(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let byte = |i: usize| u32::from(group.get(i).copied().unwrap_or(0));
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        for i in 0..4 {
            let digit = DIGITS[(bits >> (18 - 6 * i) & 63) as usize];
            out.push(if i <= group.len() { digit } else { b'=' });
        }
    }
    out
}

/// Forgiving, like the reader other card apps use: line breaks and stray characters are skipped,
/// and the web's two alternative digits are understood.
fn from_base64(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut count) = (0u32, 0);
    for byte in text {
        let digit = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => continue,
        };
        bits = bits << 6 | u32::from(digit);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn blank() -> Vec<u8> {
        picture(3, 2, |x, y| [x as u8 * 40, y as u8 * 90, 7])
    }

    fn card(png: &[u8]) -> Option<String> {
        read_card(&mut Cursor::new(png)).unwrap()
    }

    #[test]
    fn a_card_goes_in_and_comes_out() {
        let png = blank();
        assert_eq!(card(&png), None);
        let with = write_card(&png, "{\"é\":1}", "{\"v\":3}").unwrap();
        assert_eq!(card(&with).as_deref(), Some("{\"v\":3}"));

        // Writing again replaces both, and the picture is still the same picture.
        let again = write_card(&with, "{}", "{\"v\":4}").unwrap();
        assert_eq!(card(&again).as_deref(), Some("{\"v\":4}"));
        assert_eq!(again.windows(4).filter(|bytes| bytes == b"tEXt").count(), 2);
        let picture_end = png.len() - 12;
        assert_eq!(again[..picture_end], png[..picture_end]);
    }

    #[test]
    fn an_older_card_reads_whatever_its_case() {
        let mut png = blank();
        let end = png.split_off(png.len() - 12);
        write_chunk(&mut png, *b"tEXt", &text_chunk(b"Comment", "x"));
        write_chunk(&mut png, *b"tEXt", &text_chunk(b"Chara", "{\"é\":1}"));
        png.extend(end);
        assert_eq!(card(&png).as_deref(), Some("{\"é\":1}"));
    }

    #[test]
    fn a_broken_file_is_refused() {
        let png = blank();
        for bytes in [&b"GIF89a.."[..], &png[..20], &[]] {
            assert!(read_card(&mut Cursor::new(bytes)).is_err());
        }
        assert!(write_card(&png[..png.len() - 5], "{}", "{}").is_err());
    }

    #[test]
    fn base64_and_checksums() {
        for text in ["", "f", "fo", "foo", "foob", "fooba", "foobar"] {
            assert_eq!(from_base64(&to_base64(text.as_bytes())), text.as_bytes());
        }
        assert_eq!(to_base64(b"foob"), b"Zm9vYg==");
        assert_eq!(from_base64(b"Zm9v\nYmFy"), b"foobar");
        assert_eq!(from_base64(b"-_8="), [0xfb, 0xff]);
        assert_eq!(crc32(b"IEND"), 0xae42_6082);
    }
}
