//! The corners where JavaScript and Rust disagree about text and numbers.
//!
//! Cards, presets, books and scripts were written for apps that run in a browser, and what they
//! mean depends on how a browser reads them: which characters count as a space, what `"0x10"` is
//! as a number, how `1e21` prints. Everything that has to give the same answer asks here.

use serde_json::Value;

/// What `\s` matches and `trim()` removes. Rust's own list has a next-line character in it and
/// leaves the byte-order mark out.
pub fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0b}' | '\u{0c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

/// `text.trim()`.
pub fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// `text.trimStart()`.
pub fn trim_start(text: &str) -> &str {
    text.trim_start_matches(is_space)
}

/// `text.trimEnd()`.
pub fn trim_end(text: &str) -> &str {
    text.trim_end_matches(is_space)
}

/// `Number(text)` when that is a finite number. Nothing but spaces is not one, although
/// JavaScript calls it zero: nobody who left a value empty meant nought.
pub fn number(text: &str) -> Option<f64> {
    let text = trim(text);
    let radix = |digits: &str, radix: u32| {
        let whole = !digits.is_empty() && digits.chars().all(|c| c.is_digit(radix));
        whole.then(|| {
            digits.chars().filter_map(|c| c.to_digit(radix)).fold(0.0, |n, d| n * f64::from(radix) + f64::from(d))
        })
    };
    let value = match text.get(..2) {
        Some("0x" | "0X") => radix(&text[2..], 16)?,
        Some("0o" | "0O") => radix(&text[2..], 8)?,
        Some("0b" | "0B") => radix(&text[2..], 2)?,
        // Rust also reads "inf", "nan" and their long forms, which JavaScript spells differently
        // and which aren't finite either way.
        _ if text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'+' | b'-' | b'.' | b'e' | b'E')) => text.parse().ok()?,
        _ => return None,
    };
    value.is_finite().then_some(value)
}

/// `Number(value)` for something read from JSON, when that is a finite number.
pub fn to_number(value: &Value) -> Option<f64> {
    match value {
        Value::Null => Some(0.0),
        Value::Bool(on) => Some(f64::from(u8::from(*on))),
        Value::Number(n) => n.as_f64().filter(|n| n.is_finite()),
        Value::String(text) if trim(text).is_empty() => Some(0.0),
        Value::String(text) => number(text),
        Value::Array(_) | Value::Object(_) => None,
    }
}

/// `Boolean(value)`: everything but false, nought, null and empty text. `"false"` is true.
pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(on) => *on,
        Value::Number(n) => n.as_f64().is_some_and(|n| n != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `String(value)`: the shortest digits that read back the same, with an exponent only for the
/// very large and the very small.
pub fn number_to_string(value: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }
    if value.is_nan() {
        return "NaN".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if (1e-6..1e21).contains(&value.abs()) {
        return value.to_string();
    }
    let text = format!("{value:e}");
    match text.split_once('e') {
        Some((digits, exponent)) if !exponent.starts_with('-') => format!("{digits}e+{exponent}"),
        _ => text,
    }
}

/// A number as JavaScript writes it into JSON: 1, never 1.0.
pub fn json_number(number: f64) -> Value {
    if number.fract() == 0.0 { Value::from(number as i64) } else { Value::from(number) }
}

/// The hash 3.x seeds `{{pick}}` and the lore dice with. It works on UTF-16, as JavaScript's
/// strings do, so the same chat rolls the same numbers here.
pub fn hash(text: &str) -> u32 {
    text.encode_utf16()
        .fold(0i32, |hash, unit| hash.wrapping_shl(5).wrapping_sub(hash).wrapping_add(i32::from(unit)))
        .unsigned_abs()
}

/// `JSON.parse`, for text JavaScript wrote.
///
/// JavaScript can hold half of an emoji, when a reply was cut in the middle of one, and writes it
/// out as a lone `\ud83d`. That isn't text in any other language, so the half becomes the usual
/// replacement character rather than costing the whole message.
pub fn parse(text: &str) -> serde_json::Result<Value> {
    match serde_json::from_str(text) {
        Err(error) if text.contains("\\u") => match mend_surrogates(text) {
            Some(mended) => serde_json::from_str(&mended),
            None => Err(error),
        },
        result => result,
    }
}

/// `text` with every lone surrogate escape replaced, or `None` when it has none.
fn mend_surrogates(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let unit = |at: usize| -> Option<u16> {
        let digits = text.get(at..at + 6)?.strip_prefix("\\u")?;
        u16::from_str_radix(digits, 16).ok()
    };
    let mut out = String::with_capacity(text.len());
    let mut kept = 0;
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'\\' {
            at += 1;
            continue;
        }
        match unit(at) {
            Some(0xd800..=0xdbff) if matches!(unit(at + 6), Some(0xdc00..=0xdfff)) => at += 12,
            Some(0xd800..=0xdfff) => {
                out.push_str(&text[kept..at]);
                out.push_str("\\ufffd");
                at += 6;
                kept = at;
            }
            Some(_) => at += 6,
            // Any other escape is two characters, and its second can be a backslash.
            None => at += 2,
        }
    }
    (kept > 0).then(|| {
        out.push_str(&text[kept..]);
        out
    })
}

/// `JSON.stringify(value)`.
pub fn stringify(value: &impl serde::Serialize) -> String {
    write(value, Numbers(serde_json::ser::CompactFormatter))
}

/// `JSON.stringify(value, null, 4)`, the way SillyTavern writes presets and scripts.
pub fn stringify_pretty(value: &impl serde::Serialize) -> String {
    write(value, Numbers(serde_json::ser::PrettyFormatter::with_indent(b"    ")))
}

/// `JSON.stringify(value, null, 2)`, for people to read.
pub fn stringify_readable(value: &impl serde::Serialize) -> String {
    write(value, Numbers(serde_json::ser::PrettyFormatter::new()))
}

fn write(value: &impl serde::Serialize, formatter: impl serde_json::ser::Formatter) -> String {
    let mut out = Vec::new();
    let mut serializer = serde_json::Serializer::with_formatter(&mut out, formatter);
    // Writing to memory can't fail, and nothing here serialises a map with keys that aren't text.
    if value.serialize(&mut serializer).is_err() {
        return String::new();
    }
    String::from_utf8(out).unwrap_or_default()
}

/// A JSON layout that writes numbers as JavaScript does: `1`, never `1.0`.
struct Numbers<F>(F);

macro_rules! passed_on {
    ($($name:ident($($arg:ident: $kind:ty),*);)*) => {$(
        fn $name<W: ?Sized + std::io::Write>(&mut self, writer: &mut W $(, $arg: $kind)*) -> std::io::Result<()> {
            self.0.$name(writer $(, $arg)*)
        }
    )*};
}

impl<F: serde_json::ser::Formatter> serde_json::ser::Formatter for Numbers<F> {
    fn write_f64<W: ?Sized + std::io::Write>(&mut self, writer: &mut W, value: f64) -> std::io::Result<()> {
        writer.write_all(number_to_string(value).as_bytes())
    }

    passed_on! {
        begin_array();
        end_array();
        begin_array_value(first: bool);
        end_array_value();
        begin_object();
        end_object();
        begin_object_key(first: bool);
        end_object_key();
        begin_object_value();
        end_object_value();
    }
}

/// How many words there are, going by the spaces between them.
pub fn words(text: &str) -> usize {
    text.split(is_space).filter(|word| !word.is_empty()).count()
}

/// `new Date(ms).toISOString()`: how every moment in a library is written down.
pub fn date(ms: i64) -> String {
    // Days since 1970 into a calendar date (Howard Hinnant's algorithm).
    let (days, rest) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    let (hour, minute, second) = (rest / 3_600_000, rest / 60_000 % 60, rest / 1000 % 60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{:03}Z", rest % 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_written_as_javascript_does() {
        assert_eq!(date(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(date(951_782_400_000), "2000-02-29T00:00:00.000Z");
        assert_eq!(date(1_791_058_500_000), "2026-10-03T20:15:00.000Z");
        assert_eq!(date(-1), "1969-12-31T23:59:59.999Z");
    }
    use serde_json::json;

    #[test]
    fn spaces_are_javascripts() {
        assert_eq!(trim("\u{feff}\u{a0} hi\u{3000}\n"), "hi");
        // A next-line character is a space to Rust and a letter to JavaScript.
        assert_eq!(trim("\u{85}hi"), "\u{85}hi");
    }

    #[test]
    fn numbers_read_as_javascript_reads_them() {
        for (text, value) in [
            ("12", 12.0),
            (" -3.5 ", -3.5),
            ("+7", 7.0),
            (".5", 0.5),
            ("5.", 5.0),
            ("1e3", 1000.0),
            ("0x10", 16.0),
            ("0b101", 5.0),
            ("0o17", 15.0),
        ] {
            assert_eq!(number(text), Some(value), "{text}");
        }
        for text in ["", "  ", "twelve", "1_000", "12px", "Infinity", "inf", "NaN", "0x", "0xg", "1e999", "--1"] {
            assert_eq!(number(text), None, "{text}");
        }
    }

    #[test]
    fn numbers_print_as_javascript_prints_them() {
        for (value, text) in [
            (1.0, "1"),
            (-0.0, "0"),
            (0.1 + 0.2, "0.30000000000000004"),
            (1e21, "1e+21"),
            (123_456_789_012_345_680_000.0, "123456789012345680000"),
            (1.5e-7, "1.5e-7"),
            (0.000_001, "0.000001"),
            (-1.5, "-1.5"),
        ] {
            assert_eq!(number_to_string(value), text);
        }
    }

    #[test]
    fn the_hash_counts_utf_16() {
        assert_eq!(hash(""), 0);
        assert_eq!(hash("abc"), 96_354);
        // Two units, a surrogate pair, not one character: 0xd83d * 31 + 0xde00.
        assert_eq!(hash("\u{1f600}"), 0xd83d * 31 + 0xde00);
    }

    #[test]
    fn half_an_emoji_does_not_cost_the_message() {
        assert_eq!(parse(r#"["cut \ud83d"]"#).unwrap(), json!(["cut \u{fffd}"]));
        assert_eq!(parse(r#"["\ude00 tail"]"#).unwrap(), json!(["\u{fffd} tail"]));
        // A whole one is left alone, next to a broken one.
        assert_eq!(parse(r#"["\ud83d\ude00\ud83d"]"#).unwrap(), json!(["\u{1f600}\u{fffd}"]));
        // An escaped backslash isn't the start of an escape.
        assert_eq!(parse(r#"["\\ud83d"]"#).unwrap(), json!(["\\ud83d"]));
        assert!(parse("[").is_err());
    }

    #[test]
    fn json_is_written_as_javascript_writes_it() {
        let value = json!({ "b": 1.0, "a": [0.5, 2], "c": "\u{1f600}\n" });
        assert_eq!(stringify(&value), "{\"b\":1,\"a\":[0.5,2],\"c\":\"\u{1f600}\\n\"}");
        assert_eq!(
            stringify_pretty(&json!({ "a": [1.0], "b": {}, "c": [] })),
            "{\n    \"a\": [\n        1\n    ],\n    \"b\": {},\n    \"c\": []\n}"
        );
    }
}
