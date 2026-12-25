//! When a message was sent, as short as it can be said today.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};

/// How this Mac writes dates, and which day it is.
#[derive(Clone, Debug)]
pub struct Dates {
    zone: TimeZone,
    today: Date,
    /// December 18 rather than 18 December.
    month_first: bool,
    /// 14:05 rather than 2:05 PM.
    day_of_24: bool,
}

impl Dates {
    /// `locale` is a tag such as `en-GB`.
    pub fn new(now: &Zoned, locale: Option<&str>, day_of_24: bool) -> Self {
        let month_first = locale.is_some_and(|tag| {
            let tag = tag.replace('_', "-");
            ["en-US", "en-PH", "en-PR"].iter().any(|region| tag.eq_ignore_ascii_case(region))
        });
        Self { zone: now.time_zone().clone(), today: now.date(), month_first, day_of_24 }
    }

    pub fn today(&self) -> Date {
        self.today
    }

    /// The time alone today, the day with it this year, and the year with that before it.
    pub fn short(&self, sent: i64) -> Option<String> {
        let at = self.at(sent)?;
        let date = match (at.date(), self.month_first) {
            (date, _) if date == self.today => "",
            (date, false) if date.year() == self.today.year() => "%-d %b, ",
            (date, true) if date.year() == self.today.year() => "%b %-d, ",
            (_, false) => "%-d %b %Y, ",
            (_, true) => "%b %-d, %Y, ",
        };
        Some(at.strftime(&format!("{date}{}", self.time("%H:%M", "%I:%M %p"))).to_string())
    }

    /// How long ago that was today, and the day before that.
    pub fn ago(&self, sent: i64) -> Option<String> {
        self.ago_at(sent, &Timestamp::now())
    }

    fn ago_at(&self, sent: i64, now: &Timestamp) -> Option<String> {
        let day = self.at(sent)?.date();
        let minutes = now.as_millisecond().saturating_sub(sent) / 60_000;
        Some(match minutes {
            ..1 => "Just now".into(),
            1..60 => format!("{minutes} min ago"),
            _ if day == self.today => format!("{} h ago", minutes / 60),
            _ if day.tomorrow().is_ok_and(|next| next == self.today) => "Yesterday".into(),
            _ => day.strftime(if self.month_first { "%b %-d" } else { "%-d %b" }).to_string(),
        })
    }

    /// When a card was changed, to go on with a sentence.
    pub fn edited(&self, at: i64) -> Option<String> {
        self.edited_at(at, &Timestamp::now())
    }

    fn edited_at(&self, at: i64, now: &Timestamp) -> Option<String> {
        let days = (self.today - self.at(at)?.date()).get_days();
        Some(match self.ago_at(at, now)?.as_str() {
            "Just now" => "just now".into(),
            "Yesterday" => "yesterday".into(),
            _ if (2..7).contains(&days) => format!("{days} days ago"),
            said => said.to_owned(),
        })
    }

    /// Today, for something that is to say when it was made.
    pub fn stamp(&self) -> String {
        self.today.strftime(if self.month_first { "%b %-d, %Y" } else { "%-d %b %Y" }).to_string()
    }

    /// The same as somebody would say it, for a chat that was left then. A night goes on until five in the morning, and
    /// belongs to the day it began on.
    pub fn words(&self, left: i64) -> Option<String> {
        self.words_at(left, &Timestamp::now())
    }

    /// The same where there is hardly any room: a day is enough for what wasn't today.
    pub fn brief(&self, left: i64) -> Option<String> {
        self.words(left).map(|words| brief(&words))
    }

    fn words_at(&self, left: i64, now: &Timestamp) -> Option<String> {
        /// How long a month and a year are.
        const LONG: [f64; 2] = [30.44, 365.25];
        if now.as_millisecond().saturating_sub(left) < 45 * 60_000 {
            return Some("Just now".into());
        }
        let begun = |at: &Zoned| if at.hour() < 5 { at.date().yesterday() } else { Ok(at.date()) };
        let at = self.at(left)?;
        let (day, today) = (begun(&at).ok()?, begun(&now.to_zoned(self.zone.clone())).ok()?);
        let part = match at.hour() {
            5..12 => "morning",
            12..17 => "afternoon",
            17..21 => "evening",
            _ => "night",
        };
        let days = (today - day).get_days();
        let ago = |long: f64, one: &str, many: &str| match (f64::from(days) / long) as u32 {
            ..2 => one.to_owned(),
            count => format!("{count} {many} ago"),
        };
        Some(match days {
            ..=0 if part == "night" => "Tonight".into(),
            ..=0 => format!("This {part}"),
            1 if part == "night" => "Late last night".into(),
            1 => format!("Yesterday {part}"),
            2..7 => format!("{} {part}", day.strftime("%A")),
            7..14 => format!("Last {}", day.strftime("%A")),
            14..28 => format!("{} weeks ago", days / 7),
            28..365 => ago(LONG[0], "Last month", "months"),
            _ => ago(LONG[1], "Last year", "years"),
        })
    }

    /// Only the time, whichever day it was.
    pub fn clock(&self, sent: i64) -> Option<String> {
        Some(self.at(sent)?.strftime(self.time("%-H:%M", "%-I:%M %p")).to_string())
    }

    /// The day alone, for something from a while ago.
    pub fn day(&self, at: i64) -> Option<String> {
        let at = self.at(at)?;
        let date = match (at.date().year() == self.today.year(), self.month_first) {
            (true, false) => "%-d %b",
            (true, true) => "%b %-d",
            (false, false) => "%-d %b %Y",
            (false, true) => "%b %-d, %Y",
        };
        Some(at.strftime(date).to_string())
    }

    /// Everything, for a tooltip.
    pub fn full(&self, sent: i64) -> Option<String> {
        let at = self.at(sent)?;
        let date = if self.month_first { "%A, %B %-d, %Y" } else { "%A %-d %B %Y" };
        Some(at.strftime(&format!("{date} at {}", self.time("%H:%M:%S", "%-I:%M:%S %p"))).to_string())
    }

    fn time(&self, of_24: &'static str, of_12: &'static str) -> &'static str {
        if self.day_of_24 { of_24 } else { of_12 }
    }

    fn at(&self, sent: i64) -> Option<Zoned> {
        Some(Timestamp::from_millisecond(sent).ok()?.to_zoned(self.zone.clone()))
    }
}

fn brief(words: &str) -> String {
    match words.split_once(' ') {
        Some((day, "morning" | "afternoon" | "evening" | "night")) if day != "This" => day.to_owned(),
        Some(("Last", day)) if day.ends_with("day") => "Last week".into(),
        Some(("Late", _)) => "Last night".into(),
        _ => words.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_written_lately_says_how_long_ago() {
        let now = "2026-12-24T13:30:00[Europe/London]".parse::<Zoned>().expect("a time");
        let ago = |when: &str, locale| Dates::new(&now, Some(locale), true).ago_at(sent(when), &now.timestamp());
        let said = |when: &str| ago(when, "en-GB").expect("a date");
        assert_eq!(said("2026-12-24T13:29:30[Europe/London]"), "Just now");
        assert_eq!(said("2026-12-24T13:16:00[Europe/London]"), "14 min ago");
        assert_eq!(said("2026-12-24T08:10:00[Europe/London]"), "5 h ago");
        assert_eq!(said("2026-12-23T23:59:00[Europe/London]"), "Yesterday");
        assert_eq!(said("2026-12-20T21:10:00[Europe/London]"), "20 Dec");
        assert_eq!(ago("2026-12-20T21:10:00[Europe/London]", "en-US").as_deref(), Some("Dec 20"));
    }

    #[test]
    fn a_chat_was_left_when_somebody_would_say_it_was() {
        // The same moments as in 3.3's own test, on a Friday morning.
        let now = "2026-11-06T10:30:00[Europe/London]".parse::<Zoned>().expect("a time");
        let dates = Dates::new(&now, Some("en-GB"), true);
        for (left, said) in [
            ("2026-11-06T10:00", "Just now"),
            ("2026-11-06T07:00", "This morning"),
            ("2026-11-06T01:00", "Late last night"),
            ("2026-11-05T23:00", "Late last night"),
            ("2026-11-05T15:00", "Yesterday afternoon"),
            ("2026-11-02T19:00", "Monday evening"),
            ("2026-11-03T02:00", "Monday night"),
            ("2026-10-28T12:00", "Last Wednesday"),
            ("2026-10-20T12:00", "2 weeks ago"),
            ("2026-10-13T12:00", "3 weeks ago"),
            ("2026-09-25T12:00", "Last month"),
            ("2026-07-01T12:00", "4 months ago"),
            ("2025-11-20T12:00", "11 months ago"),
            ("2025-06-01T12:00", "Last year"),
            ("2023-06-01T12:00", "3 years ago"),
        ] {
            let left = sent(&format!("{left}:00[Europe/London]"));
            assert_eq!(dates.words_at(left, &now.timestamp()).as_deref(), Some(said));
        }
        for (words, said) in [
            ("This afternoon", "This afternoon"),
            ("Tonight", "Tonight"),
            ("Late last night", "Last night"),
            ("Yesterday evening", "Yesterday"),
            ("Wednesday night", "Wednesday"),
            ("Last Wednesday", "Last week"),
            ("Last month", "Last month"),
            ("2 weeks ago", "2 weeks ago"),
        ] {
            assert_eq!(brief(words), said);
        }
        // It is still the same night after midnight.
        let now = "2026-11-06T01:30:00[Europe/London]".parse::<Zoned>().expect("a time");
        let dates = Dates::new(&now, Some("en-GB"), true);
        let said = |left: &str| dates.words_at(sent(left), &now.timestamp()).expect("a time");
        assert_eq!(said("2026-11-05T19:00:00[Europe/London]"), "This evening");
        assert_eq!(said("2026-11-06T00:20:00[Europe/London]"), "Tonight");
        assert_eq!(said("2026-11-05T01:20:00[Europe/London]"), "Late last night");
    }

    fn sent(when: &str) -> i64 {
        when.parse::<Zoned>().expect("a time").timestamp().as_millisecond()
    }

    #[test]
    fn a_date_says_no_more_than_it_needs_to() {
        let now: Zoned = "2026-12-22T18:30[Europe/London]".parse().expect("a time");
        let dates = Dates::new(&now, Some("en-GB"), true);
        assert_eq!(dates.short(sent("2026-12-22T09:05[Europe/London]")).as_deref(), Some("09:05"));
        assert_eq!(dates.short(sent("2026-12-21T23:59[Europe/London]")).as_deref(), Some("21 Dec, 23:59"));
        assert_eq!(dates.short(sent("2025-03-04T14:05[Europe/London]")).as_deref(), Some("4 Mar 2025, 14:05"));
        assert_eq!(dates.clock(sent("2025-03-04T09:05[Europe/London]")).as_deref(), Some("9:05"));
        assert_eq!(
            dates.full(sent("2026-12-22T09:05:07[Europe/London]")).as_deref(),
            Some("Tuesday 22 December 2026 at 09:05:07")
        );
    }

    #[test]
    fn america_puts_the_month_first() {
        let now: Zoned = "2026-12-22T18:30[America/New_York]".parse().expect("a time");
        let dates = Dates::new(&now, Some("en-US"), false);
        assert_eq!(dates.short(sent("2026-12-22T14:05[America/New_York]")).as_deref(), Some("02:05 PM"));
        assert_eq!(dates.short(sent("2026-12-18T14:05[America/New_York]")).as_deref(), Some("Dec 18, 02:05 PM"));
        assert_eq!(
            dates.full(sent("2026-12-18T14:05:09[America/New_York]")).as_deref(),
            Some("Friday, December 18, 2026 at 2:05:09 PM")
        );
    }
}
