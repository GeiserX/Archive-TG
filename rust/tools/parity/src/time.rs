// SPDX-License-Identifier: GPL-3.0-or-later
//! Timestamps as the archives and the viewers write them, exact to the microsecond.

use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

use regex::Regex;

const SECOND: i64 = 1_000_000;
const DAY: i64 = 86_400 * SECOND;

/// Microseconds since 1970 in UTC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stamp(pub i64);

/// A timestamp and how it was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    pub at: Stamp,
    /// The number of digits after the seconds.
    pub fraction: usize,
    /// `Z`, `+02:00`, `+0200` or `+02`. Without one the value is UTC.
    pub offset: Option<String>,
}

static SHAPE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^([0-9]{4})-([0-9]{2})-([0-9]{2})[ T]([0-9]{2}):([0-9]{2}):([0-9]{2})(?:\.([0-9]{1,9}))?(Z|[+-][0-9]{2}(?::?[0-9]{2})?)?$",
    )
    .expect("a valid pattern")
});

fn leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn month_days(year: i64, month: i64) -> i64 {
    match month {
        2 if leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days from 1970-01-01 to a date of the Gregorian calendar.
fn days(year: i64, month: i64, day: i64) -> i64 {
    let before = year - 1;
    let years = before * 365 + before / 4 - before / 100 + before / 400 - 719_162;
    years + (1..month).map(|m| month_days(year, m)).sum::<i64>() + day - 1
}

/// Read a timestamp. Digits below a microsecond are cut, never rounded.
pub fn read(text: &str) -> Option<Written> {
    let found = SHAPE.captures(text)?;
    let number = |index: usize| found[index].parse::<i64>().ok();
    let (year, month, day) = (number(1)?, number(2)?, number(3)?);
    let (hour, minute, second) = (number(4)?, number(5)?, number(6)?);
    let valid = year > 0
        && (1..=12).contains(&month)
        && (1..=month_days(year, month)).contains(&day)
        && hour < 24
        && minute < 60
        && second < 60;
    if !valid {
        return None;
    }
    let fraction = found.get(7).map_or("", |digits| digits.as_str());
    let micros: i64 = format!("{fraction:0<6}")[..6].parse().ok()?;
    let seconds = hour * 3600 + minute * 60 + second;
    let mut at = days(year, month, day) * DAY + seconds * SECOND + micros;
    let offset = found.get(8).map(|offset| offset.as_str());
    if let Some(offset) = offset.filter(|offset| *offset != "Z") {
        let digits = offset[1..].replace(':', "");
        let hours: i64 = digits[..2].parse().ok()?;
        let minutes: i64 = if digits.len() == 2 {
            0
        } else {
            digits[2..].parse().ok()?
        };
        if hours > 23 || minutes > 59 {
            return None;
        }
        let east = (hours * 3600 + minutes * 60) * SECOND;
        at -= if offset.starts_with('-') { -east } else { east };
    }
    Some(Written {
        at: Stamp(at),
        fraction: fraction.len(),
        offset: offset.map(str::to_owned),
    })
}

impl Stamp {
    pub fn now() -> Self {
        let passed = SystemTime::now().duration_since(UNIX_EPOCH);
        let micros = passed.expect("a clock after 1970").as_micros();
        Self(i64::try_from(micros).expect("a clock before the year 292277"))
    }

    pub fn floor_second(self) -> Self {
        Self(self.0.div_euclid(SECOND) * SECOND)
    }

    pub fn plus_seconds(self, seconds: i64) -> Self {
        Self(self.0 + seconds * SECOND)
    }

    /// `2020-01-02T03:04:05`, with six more digits if the microseconds are not zero.
    pub fn iso(self) -> String {
        let mut left = self.0.div_euclid(DAY);
        let clock = self.0.rem_euclid(DAY);
        let (mut year, mut month) = (1970, 1);
        let length = |year| if leap(year) { 366 } else { 365 };
        while left < 0 {
            year -= 1;
            left += length(year);
        }
        while left >= length(year) {
            left -= length(year);
            year += 1;
        }
        while left >= month_days(year, month) {
            left -= month_days(year, month);
            month += 1;
        }
        let (seconds, micros) = (clock / SECOND, clock % SECOND);
        let (hour, minute, second) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
        let day = left + 1;
        let mut text = format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}");
        if micros != 0 {
            text.push_str(&format!(".{micros:06}"));
        }
        text
    }
}

/// The wall-clock time of one migration.
#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub start: Stamp,
    pub end: Stamp,
}

impl Window {
    /// SQLite's CURRENT_TIMESTAMP drops the fraction, so the window starts on a whole second.
    pub fn contains(&self, at: Stamp) -> bool {
        self.start.floor_second() <= at && at <= self.end.plus_seconds(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Stamp {
        read(text).expect(text).at
    }

    #[test]
    fn a_timestamp_survives_a_round_trip() {
        for text in [
            "1970-01-01T00:00:00",
            "1969-12-31T23:59:59.999999",
            "0001-01-01T00:00:00",
            "2000-02-29T12:00:00.000001",
            "2024-12-31T23:59:59",
            "9999-12-31T23:59:59.999999",
        ] {
            assert_eq!(at(text).iso(), text);
        }
        assert_eq!(at("1970-01-02 00:00:01.5").0, 86_401_500_000);
        assert_eq!(
            at("2020-01-02T03:04:05.123456789"),
            at("2020-01-02 03:04:05.123456")
        );
    }

    #[test]
    fn an_offset_names_the_same_instant() {
        let utc = at("2026-01-02T03:04:05");
        for text in [
            "2026-01-02T03:04:05Z",
            "2026-01-02T03:04:05+00",
            "2026-01-02T05:04:05+02",
            "2026-01-01 22:04:05-05",
            "2026-01-02T05:04:05+02:00",
            "2026-01-01 21:34:05-0530",
        ] {
            assert_eq!(at(text), utc, "{text}");
        }
        let written = read("2026-01-02T05:04:05.12+02:00").unwrap();
        assert_eq!(
            (written.fraction, written.offset.as_deref()),
            (2, Some("+02:00"))
        );
    }

    #[test]
    fn a_value_that_is_no_timestamp_is_refused() {
        for text in [
            "2023-02-29 00:00:00",
            "2024-13-01 00:00:00",
            "2024-00-01 00:00:00",
            "2024-04-31 00:00:00",
            "0000-01-01 00:00:00",
            "2024-01-01 24:00:00",
            "2024-01-01 00:60:00",
            "2024-01-01 00:00:60",
            "2024-01-01 00:00:00+24:00",
            "2024-01-01 00:00:00+24",
            "2024-01-01 00:00:00+02:",
            "2024-01-01 00:00:00+2",
            "2024-01-01 00:00",
            "2024-01-01",
            "at 2024-01-01 00:00:00",
            "2024-01-01 00:00:00\n",
            "٢٠٢٤-01-01 00:00:00",
            "",
        ] {
            assert_eq!(read(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_window_covers_whole_seconds_and_one_more() {
        let window = Window {
            start: at("2026-12-12 10:00:00.5"),
            end: at("2026-12-12 10:00:03"),
        };
        for (text, inside) in [
            ("2026-12-12 10:00:00", true),
            ("2026-12-12T10:00:04", true),
            ("2026-12-12 10:00:05", false),
            ("2026-12-12 09:59:59", false),
        ] {
            assert_eq!(window.contains(at(text)), inside, "{text}");
        }
    }
}
