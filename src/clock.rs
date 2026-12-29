// SPDX-License-Identifier: GPL-3.0-or-later
//! How times and lengths of time read on screen: 12-hour clock by default
//! ("7:42 PM"), or 24-hour ("19:42") when the switch in Settings is on.
//! Logs and exported reports keep their own 24-hour times with seconds, so
//! they sort and can't be mistaken for morning or evening.

use chrono::{DateTime, Datelike, Local, NaiveDateTime, TimeZone};
use std::sync::atomic::{AtomicBool, Ordering};

static TWENTY_FOUR: AtomicBool = AtomicBool::new(false);

/// Follow the "24-hour clock" setting.
pub fn set_24h(on: bool) {
    TWENTY_FOUR.store(on, Ordering::Relaxed);
}

fn is_24h() -> bool {
    TWENTY_FOUR.load(Ordering::Relaxed)
}

/// "7:42 PM" or "19:42".
pub fn hm<Tz: TimeZone>(t: &DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    hm_as(t, is_24h())
}

fn hm_as<Tz: TimeZone>(t: &DateTime<Tz>, h24: bool) -> String
where
    Tz::Offset: std::fmt::Display,
{
    if h24 {
        t.format("%H:%M").to_string()
    } else {
        t.format("%-I:%M %p").to_string()
    }
}

/// "today 7:42 PM", or "Nov 26, 6:38 PM" ("Nov 26, 2025, 6:38 PM"
/// in another year).
pub fn when(t: &DateTime<Local>) -> String {
    let now = Local::now();
    if t.date_naive() == now.date_naive() {
        format!("today {}", hm(t))
    } else if t.year() == now.year() {
        format!("{}, {}", t.format("%b %-d"), hm(t))
    } else {
        format!("{}, {}", t.format("%b %-d, %Y"), hm(t))
    }
}

/// A saved "2026-11-30 19:27" stamp, as `when` shows it (the stamp itself
/// if it doesn't read as one).
pub fn stamp(s: &str) -> String {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M")
        .ok()
        .and_then(|n| Local.from_local_datetime(&n).single())
        .map(|t| when(&t))
        .unwrap_or_else(|| s.to_string())
}

/// A "2026-11-30" date as a heading: "Today", "Yesterday", "Monday, Nov 23",
/// or "Nov 23, 2025" in another year.
pub fn day(date: &str) -> String {
    let Ok(d) = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d") else {
        return date.to_string();
    };
    let today = Local::now().date_naive();
    if d == today {
        "Today".into()
    } else if Some(d) == today.pred_opt() {
        "Yesterday".into()
    } else if d.year() == today.year() {
        d.format("%A, %b %-d").to_string()
    } else {
        d.format("%b %-d, %Y").to_string()
    }
}

/// A saved RFC 3339 time ("2026-11-30T19:27:04-08:00"), as `when` shows it.
pub fn iso(s: &str) -> String {
    DateTime::parse_from_rfc3339(s)
        .map(|t| when(&t.with_timezone(&Local)))
        .unwrap_or_else(|_| s.get(..16).unwrap_or(s).replace('T', " "))
}

/// A length of time: "45 ms", "1.8 s", "42 s", "1 min 43 s", "1 h 5 min".
pub fn took(ms: u128) -> String {
    if ms < 1000 {
        return format!("{ms} ms");
    }
    // (9.96 s would round to "10.0 s": that's "10 s".)
    if ms < 9_950 {
        return format!("{:.1} s", ms as f64 / 1000.0);
    }
    let secs = (ms + 500) / 1000;
    if secs < 60 {
        format!("{secs} s")
    } else if secs < 3600 {
        match secs % 60 {
            0 => format!("{} min", secs / 60),
            s => format!("{} min {s} s", secs / 60),
        }
    } else {
        match (secs % 3600) / 60 {
            0 => format!("{} h", secs / 3600),
            m => format!("{} h {m} min", secs / 3600),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_of_time_read_naturally() {
        assert_eq!(took(0), "0 ms");
        assert_eq!(took(11), "11 ms");
        assert_eq!(took(1200), "1.2 s");
        assert_eq!(took(1839), "1.8 s");
        assert_eq!(took(9_949), "9.9 s");
        assert_eq!(took(9_960), "10 s");
        assert_eq!(took(42_300), "42 s");
        assert_eq!(took(60_000), "1 min");
        assert_eq!(took(102_601), "1 min 43 s");
        assert_eq!(took(3_900_000), "1 h 5 min");
    }

    #[test]
    fn clock_follows_the_setting() {
        let t = Local.with_ymd_and_hms(2026, 11, 30, 19, 5, 0).unwrap();
        let m = Local.with_ymd_and_hms(2026, 11, 30, 0, 30, 0).unwrap();
        // (The setting itself is left alone: other tests run alongside.)
        assert_eq!(hm_as(&t, false), "7:05 PM");
        assert_eq!(hm_as(&m, false), "12:30 AM");
        assert_eq!(hm_as(&t, true), "19:05");
        assert_eq!(stamp("not a time"), "not a time");
        assert_eq!(day("2020-01-02"), "Jan 2, 2020");
        assert_eq!(day(&Local::now().format("%Y-%m-%d").to_string()), "Today");
        assert!(iso("2020-01-02T19:05:00+00:00").starts_with("Jan 2, 2020, "));
        assert_eq!(iso("2020-01-02T19:05"), "2020-01-02 19:05");
        assert!(stamp("2020-01-02 19:05").starts_with("Jan 2, 2020, "));
    }
}
