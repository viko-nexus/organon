//! The RRULE helpers automations use (`@organon/shared/rrule`): occurrences in real UTC with the
//! zone's DST, the English schedule text, and the checks the store runs before it saves.
//!
//! As the original, the rule runs on floating wall-clock dates (here: UTC with the zone's wall
//! clock), and each occurrence is then placed in the automation's zone.

use std::collections::BTreeMap;
use std::str::FromStr;

use chrono::{DateTime, LocalResult, NaiveDateTime, TimeZone, Timelike, Utc};

/// An IANA zone name as `Intl.DateTimeFormat` takes it.
// shortcut: names are matched case-sensitively, where Intl ignores case; the pickers send the
// canonical spelling.
pub(crate) fn zone(name: &str) -> Option<chrono_tz::Tz> {
    chrono_tz::Tz::from_str(name).ok()
}

fn wall_clock(at_ms: i64, zone: chrono_tz::Tz) -> Option<NaiveDateTime> {
    let utc = DateTime::<Utc>::from_timestamp_millis(at_ms)?;
    Some(zone.from_utc_datetime(&utc.naive_utc()).naive_local())
}

/// `rruleDateToUtc`: a wall-clock time in `zone` as real UTC. In a DST gap the time moves on by
/// the gap, as JavaScript's local dates do; in an overlap the earlier instant wins.
fn wall_to_utc(wall: NaiveDateTime, zone: chrono_tz::Tz) -> Option<i64> {
    match zone.from_local_datetime(&wall) {
        LocalResult::Single(at) | LocalResult::Ambiguous(at, _) => Some(at.timestamp_millis()),
        LocalResult::None => {
            // The offset from before the gap places the time after it.
            let before = zone.from_utc_datetime(&(wall - chrono::Duration::hours(3)));
            use chrono::Offset;
            let offset = before.offset().fix().local_minus_utc();
            Some(
                (wall - chrono::Duration::seconds(i64::from(offset)))
                    .and_utc()
                    .timestamp_millis(),
            )
        }
    }
}

/// `nextOccurrenceAfter`: the first occurrence strictly after `after_ms`, in real UTC ms. `Err`
/// when the rule or the zone cannot be read, `Ok(None)` when it has run out.
pub(crate) fn next_after(
    rrule: &str,
    dtstart_ms: i64,
    timezone: &str,
    after_ms: i64,
) -> Result<Option<i64>, String> {
    after(rrule, dtstart_ms, timezone, after_ms, |at| at.next())
}

/// `nextOccurrences`: up to `count` occurrences after `after_ms`.
pub(crate) fn next_n(
    rrule: &str,
    dtstart_ms: i64,
    timezone: &str,
    after_ms: i64,
    count: usize,
) -> Result<Vec<i64>, String> {
    after(rrule, dtstart_ms, timezone, after_ms, |at| {
        at.take(count).collect()
    })
}

/// Hands `read` the rule's occurrences strictly after `after_ms`, in real UTC ms.
fn after<T>(
    rrule: &str,
    dtstart_ms: i64,
    timezone: &str,
    after_ms: i64,
    read: impl FnOnce(&mut dyn Iterator<Item = i64>) -> T,
) -> Result<T, String> {
    let zone = zone(timezone).ok_or_else(|| format!("Invalid time zone: {timezone}"))?;
    let start = wall_clock(dtstart_ms, zone)
        .ok_or("Invalid schedule start")?
        .with_nanosecond(0)
        .ok_or("Invalid schedule start")?;
    let after = wall_clock(after_ms, zone)
        .ok_or("Invalid date")?
        .with_nanosecond(0)
        .ok_or("Invalid date")?;
    let floating = |wall: NaiveDateTime| rrule::Tz::UTC.from_utc_datetime(&wall);
    let rule = rrule::RRule::from_str(rrule).map_err(|e| e.to_string())?;
    let set = rule
        .build(floating(start))
        .map_err(|e| e.to_string())?
        .limit();
    let after = floating(after);
    let mut occurrences = (&set)
        .into_iter()
        .skip_while(|at| *at <= after)
        .filter_map(|at| wall_to_utc(at.naive_utc(), zone));
    Ok(read(&mut occurrences))
}

/// `parseRruleParts`: `KEY=value` pairs, keys upper-cased; `None` without a `FREQ`.
fn parts(rrule: &str) -> Option<BTreeMap<String, String>> {
    let mut parts = BTreeMap::new();
    for segment in rrule.split(';') {
        let segment = segment.trim();
        if segment.is_empty() {
            continue;
        }
        let (key, value) = segment.split_once('=')?;
        let (key, value) = (key.trim().to_uppercase(), value.trim());
        if key.is_empty() || value.is_empty() {
            return None;
        }
        parts.insert(key, value.to_owned());
    }
    parts.contains_key("FREQ").then_some(parts)
}

/// `rruleProblem`: `Some("unparseable")`, `Some("exhausted")`, or `None` for a usable rule.
pub(crate) fn problem(rrule: &str, now_ms: i64) -> Option<&'static str> {
    if parts(rrule).is_none() {
        return Some("unparseable");
    }
    match next_after(rrule, now_ms, "UTC", now_ms) {
        Ok(Some(_)) => None,
        Ok(None) => Some("exhausted"),
        Err(_) => Some("unparseable"),
    }
}

/// `parseInt`: the leading integer, if any.
fn int(value: Option<&String>) -> Option<i64> {
    let value = value?.trim();
    let sign = usize::from(value.starts_with(['-', '+']));
    let digits = value[sign..].bytes().take_while(u8::is_ascii_digit).count();
    (digits > 0).then(|| value[..sign + digits].parse().ok())?
}

const DAYS: [(&str, &str, &str); 7] = [
    ("MO", "Mon", "Monday"),
    ("TU", "Tue", "Tuesday"),
    ("WE", "Wed", "Wednesday"),
    ("TH", "Thu", "Thursday"),
    ("FR", "Fri", "Friday"),
    ("SA", "Sat", "Saturday"),
    ("SU", "Sun", "Sunday"),
];

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

fn day_index(day: &str) -> Option<usize> {
    DAYS.iter().position(|(code, _, _)| *code == day)
}

/// `en-US` `hour: numeric, minute: 2-digit`, as a desktop with no app locale formatted it.
// shortcut: Node writes U+202F before AM/PM; a plain space reads the same in the CLI.
fn time_of_day(hour: i64, minute: i64) -> String {
    let h = hour.rem_euclid(24);
    let shown = if h % 12 == 0 { 12 } else { h % 12 };
    format!(
        "{shown}:{:02} {}",
        minute.rem_euclid(60),
        if h < 12 { "AM" } else { "PM" }
    )
}

fn plural(count: i64, one: &str, other: &str) -> String {
    format!("Every {count} {}", if count == 1 { one } else { other })
}

fn ordinal(n: i64) -> String {
    let suffix = match (n % 10, n % 100) {
        (1, r) if r != 11 => "st",
        (2, r) if r != 12 => "nd",
        (3, r) if r != 13 => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// `describeSchedule` in English: "Weekdays at 9:00 AM", or "Custom" for what it does not word.
pub(crate) fn describe(rrule: &str) -> String {
    const CUSTOM: &str = "Custom";
    let Some(parts) = parts(rrule) else {
        return CUSTOM.into();
    };
    let list = ["BYHOUR", "BYMINUTE", "BYSECOND", "BYMONTH", "BYMONTHDAY"]
        .iter()
        .any(|key| parts.get(*key).is_some_and(|v| v.contains(',')));
    if ["BYSETPOS", "BYYEARDAY", "BYWEEKNO", "COUNT", "UNTIL"]
        .iter()
        .any(|key| parts.contains_key(*key))
        || list
    {
        return CUSTOM.into();
    }
    let interval = int(parts.get("INTERVAL")).unwrap_or(1);
    let hour = int(parts.get("BYHOUR"));
    let minute = int(parts.get("BYMINUTE")).unwrap_or(0);
    let mut days: Vec<usize> = parts
        .get("BYDAY")
        .map(|v| {
            v.split(',')
                .filter_map(|d| day_index(&d.trim().to_uppercase()))
                .collect()
        })
        .unwrap_or_default();
    let month = int(parts.get("BYMONTH"));
    let month_day = int(parts.get("BYMONTHDAY"));
    let time = hour.map(|h| time_of_day(h, minute));
    let at = |text: String| match &time {
        Some(time) => format!("{text} at {time}"),
        None => text,
    };
    let long = |i: usize| DAYS[i].2.to_owned();
    match parts.get("FREQ").map(String::as_str) {
        Some("MINUTELY") if interval == 1 => "Every minute".into(),
        Some("MINUTELY") => plural(interval, "minute", "minutes"),
        Some("HOURLY") if interval == 1 => "Hourly".into(),
        Some("HOURLY") => plural(interval, "hour", "hours"),
        Some("DAILY") if interval == 1 => at("Daily".into()),
        Some("DAILY") => at(plural(interval, "day", "days")),
        Some("WEEKLY") => {
            if interval != 1 {
                return match days.as_slice() {
                    [day] => at(format!(
                        "{} on {}",
                        plural(interval, "week", "weeks"),
                        long(*day)
                    )),
                    _ => CUSTOM.into(),
                };
            }
            // `sameSet` compares the sorted lists, duplicates included.
            days.sort_unstable();
            match days.as_slice() {
                [] => at("Weekly".into()),
                [0, 1, 2, 3, 4] => at("Weekdays".into()),
                [5, 6] => at("Weekends".into()),
                [day] => at(format!("Every {}", long(*day))),
                _ => {
                    let list = days
                        .iter()
                        .map(|d| DAYS[*d].1)
                        .collect::<Vec<_>>()
                        .join(", ");
                    at(list)
                }
            }
        }
        Some("MONTHLY") if interval != 1 => CUSTOM.into(),
        Some("MONTHLY") => match month_day {
            Some(-1) => at("Last day of each month".into()),
            Some(day @ 1..=31) => at(format!("Monthly on the {}", ordinal(day))),
            _ => match days.as_slice() {
                [day] => at(format!("Monthly on {}", long(*day))),
                _ => at("Monthly".into()),
            },
        },
        Some("YEARLY") if interval != 1 => CUSTOM.into(),
        Some("YEARLY") => match (month, month_day) {
            (Some(m), Some(d)) => {
                let name = usize::try_from(m - 1)
                    .ok()
                    .and_then(|i| MONTHS.get(i))
                    .map_or_else(|| m.to_string(), |name| (*name).to_owned());
                at(format!("Annually on {name} {d}"))
            }
            _ => at("Annually".into()),
        },
        _ => CUSTOM.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(iso: &str) -> i64 {
        crate::js::parse_iso(iso).unwrap_or_else(|| panic!("{iso}"))
    }

    #[test]
    fn daily_at_nine_in_jakarta_is_two_utc() {
        let next = next_after(
            "FREQ=DAILY;BYHOUR=9;BYMINUTE=0",
            ms("2026-11-01T02:00:00.000Z"),
            "Asia/Jakarta",
            ms("2026-11-18T00:00:33.000Z"),
        );
        assert_eq!(next, Ok(Some(ms("2026-11-18T02:00:00.000Z"))));
    }

    #[test]
    fn occurrences_keep_the_wall_clock_across_dst() {
        // 9:00 in New York is 14:00 UTC before 2027-03-14 and 13:00 UTC after.
        let runs = next_n(
            "FREQ=DAILY;BYHOUR=9;BYMINUTE=0",
            ms("2027-03-01T14:00:00.000Z"),
            "America/New_York",
            ms("2027-03-13T15:00:00.000Z"),
            2,
        );
        assert_eq!(
            runs,
            Ok(vec![
                ms("2027-03-14T13:00:00.000Z"),
                ms("2027-03-15T13:00:00.000Z")
            ])
        );
    }

    #[test]
    fn a_time_in_the_spring_gap_moves_on_by_the_gap() {
        let next = next_after(
            "FREQ=DAILY;BYHOUR=2;BYMINUTE=30",
            ms("2027-03-01T07:30:00.000Z"),
            "America/New_York",
            ms("2027-03-13T12:00:00.000Z"),
        );
        // 02:30 does not exist on 2027-03-14: 03:30 EDT.
        assert_eq!(next, Ok(Some(ms("2027-03-14T07:30:00.000Z"))));
    }

    #[test]
    fn next_is_strictly_after() {
        let at = ms("2027-01-01T09:00:00.000Z");
        let next = next_after("FREQ=HOURLY", at, "UTC", at);
        assert_eq!(next, Ok(Some(at + 3_600_000)));
    }

    #[test]
    fn problems() {
        let now = ms("2027-01-01T00:00:00.000Z");
        assert_eq!(problem("FREQ=DAILY", now), None);
        assert_eq!(problem("NOPE", now), Some("unparseable"));
        assert_eq!(problem("FREQ=NEVER", now), Some("unparseable"));
        assert_eq!(problem("FREQ=DAILY;COUNT=1", now), Some("exhausted"));
        assert_eq!(
            next_after("FREQ=DAILY", now, "Mars/Olympus", now).map(|_| ()),
            Err("Invalid time zone: Mars/Olympus".into())
        );
    }

    #[test]
    fn describes_as_the_original() {
        for (rule, text) in [
            ("FREQ=MINUTELY", "Every minute"),
            ("FREQ=MINUTELY;INTERVAL=15", "Every 15 minutes"),
            ("FREQ=HOURLY", "Hourly"),
            ("FREQ=HOURLY;INTERVAL=2", "Every 2 hours"),
            ("FREQ=DAILY;BYHOUR=9;BYMINUTE=0", "Daily at 9:00 AM"),
            ("FREQ=DAILY", "Daily"),
            ("FREQ=DAILY;INTERVAL=3;BYHOUR=8", "Every 3 days at 8:00 AM"),
            (
                "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR;BYHOUR=9;BYMINUTE=0",
                "Weekdays at 9:00 AM",
            ),
            ("FREQ=WEEKLY;BYDAY=FR,TH,WE,TU,MO", "Weekdays"),
            ("FREQ=WEEKLY;BYDAY=SA,SU", "Weekends"),
            (
                "FREQ=WEEKLY;BYDAY=MO;BYHOUR=10;BYMINUTE=0",
                "Every Monday at 10:00 AM",
            ),
            ("FREQ=WEEKLY;BYDAY=FR,MO,WE", "Mon, Wed, Fri"),
            (
                "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO;BYHOUR=9",
                "Every 2 weeks on Monday at 9:00 AM",
            ),
            ("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE", "Custom"),
            ("FREQ=MONTHLY;BYMONTHDAY=1", "Monthly on the 1st"),
            ("FREQ=MONTHLY;BYMONTHDAY=11", "Monthly on the 11th"),
            ("FREQ=MONTHLY;BYMONTHDAY=22", "Monthly on the 22nd"),
            ("FREQ=MONTHLY;BYMONTHDAY=23", "Monthly on the 23rd"),
            ("FREQ=MONTHLY;BYMONTHDAY=-1", "Last day of each month"),
            (
                "FREQ=YEARLY;BYMONTH=1;BYMONTHDAY=1",
                "Annually on January 1",
            ),
            ("FREQ=DAILY;BYHOUR=13,14", "Custom"),
            ("FREQ=DAILY;COUNT=3", "Custom"),
            ("NOPE", "Custom"),
            ("FREQ=DAILY;BYHOUR=0", "Daily at 12:00 AM"),
            ("FREQ=DAILY;BYHOUR=12;BYMINUTE=5", "Daily at 12:05 PM"),
        ] {
            assert_eq!(describe(rule), text, "{rule}");
        }
    }
}
