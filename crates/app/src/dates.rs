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

    /// Only the time, whichever day it was.
    pub fn clock(&self, sent: i64) -> Option<String> {
        Some(self.at(sent)?.strftime(self.time("%-H:%M", "%-I:%M %p")).to_string())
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

#[cfg(test)]
mod tests {
    use super::*;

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
