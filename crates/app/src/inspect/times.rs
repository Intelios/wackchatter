//! How times and numbers are written, and which replies the list shows on which scale.

use std::ops::RangeInclusive;

use wackchatter_engine::inspect::Turn;

/// How many replies the list shows at once.
pub const SHOWN: usize = 20;

/// A time in milliseconds, as exact as it is worth saying.
pub fn seconds(took: f64) -> String {
    // Rounded first, or a second would be missing just before a minute is full.
    let whole = (took / 1000.0).round() as u64;
    if took < 1000.0 {
        format!("{:.2}s", took / 1000.0)
    } else if took < 9950.0 {
        format!("{:.1}s", took / 1000.0)
    } else if whole < 120 {
        format!("{whole}s")
    } else {
        format!("{}m {}s", whole / 60, whole % 60)
    }
}

/// 12,345.
pub fn grouped(count: u64) -> String {
    let digits = count.to_string();
    let mut grouped = String::new();
    for (n, digit) in digits.chars().enumerate() {
        if n > 0 && (digits.len() - n).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

/// How long the full width of a row stands for. Nine in ten fit with some room to spare, and one
/// that took forever doesn't flatten the rest.
pub fn scale(turns: &[Turn]) -> f64 {
    scale_of(turns.iter().filter_map(|turn| turn.main().total).collect())
}

fn scale_of(mut totals: Vec<f64>) -> f64 {
    totals.retain(|total| *total > 0.0);
    totals.sort_by(f64::total_cmp);
    if totals.is_empty() {
        return 1000.0;
    }
    let most = totals[((totals.len() - 1) as f64 * 0.9) as usize];
    f64::max(1000.0, (most * 1.35 / 1000.0).ceil() * 1000.0)
}

/// The middle one of all times, and the reply that took longest.
pub fn middle_and_slowest(turns: &[Turn]) -> Option<(f64, &Turn)> {
    let mut totals: Vec<f64> = turns.iter().filter_map(|turn| turn.main().total).collect();
    totals.sort_by(f64::total_cmp);
    let longest = *totals.last()?;
    let slowest = turns.iter().find(|turn| turn.main().total == Some(longest))?;
    Some((totals[totals.len() / 2], slowest))
}

/// The replies in the list, with the picked one among them.
pub fn shown(count: usize, picked: usize) -> RangeInclusive<usize> {
    if count <= SHOWN {
        return 0..=count.saturating_sub(1);
    }
    let last = (picked + SHOWN / 2 - 1).max(SHOWN - 1).min(count - 1);
    last + 1 - SHOWN..=last
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_as_exact_as_it_is_worth() {
        let said = [0.0, 312.0, 7310.0, 9960.0, 41_200.0, 119_400.0, 119_600.0, 150_000.0, 179_800.0].map(seconds);
        assert_eq!(said, ["0.00s", "0.31s", "7.3s", "10s", "41s", "119s", "2m 0s", "2m 30s", "3m 0s"]);
    }

    #[test]
    fn long_numbers_are_grouped() {
        assert_eq!([0, 999, 1000, 1_234_567].map(grouped), ["0", "999", "1,000", "1,234,567"]);
    }

    #[test]
    fn one_slow_reply_doesnt_flatten_the_rest() {
        let totals = [6000, 7000, 6500, 8000, 7200, 6100, 6900, 7500, 7000, 41_000].map(f64::from);
        assert_eq!((scale_of(totals.into()), scale_of(Vec::new())), (11_000.0, 1000.0));
    }

    #[test]
    fn the_picked_reply_is_among_those_shown() {
        assert_eq!(
            [(64, 63), (64, 40), (64, 2), (8, 3)].map(|(count, picked)| shown(count, picked)),
            [44..=63, 30..=49, 0..=19, 0..=7]
        );
    }
}
