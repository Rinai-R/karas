//! When a schedule is due. Times of day are read on the wall clock of its time zone, so days with
//! a clock change neither lose nor repeat one.

use anyhow::{Context, Result, bail, ensure};
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use serde::{Deserialize, Serialize};

use crate::i18n::Trouble;

const MINUTE: i64 = 60_000;
/// February 29 can be 8 years away.
const MOST_DAYS: usize = 9 * 366;
pub const FEWEST_MINUTES: u32 = 5;
const MOST_MINUTES: u32 = 7 * 24 * 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum When {
    /// At a time on these days of the week, 1 is Monday.
    Days { days: Vec<u8>, hour: u8, minute: u8 },
    /// Counted from when it was turned on. It turns itself off after so many runs or hours.
    Every {
        minutes: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        most_runs: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        most_hours: Option<u32>,
    },
    Cron { expression: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub when: When,
    /// An IANA name, or empty for this computer's, wherever that is.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub timezone: String,
}

impl Schedule {
    /// The schedule ready to be asked, or what is wrong with it.
    pub fn rule(&self) -> Result<Rule> {
        let zone = zone(&self.timezone)?;
        let times = match &self.when {
            When::Every { minutes, most_runs, most_hours } => {
                ensure!(
                    (FEWEST_MINUTES..=MOST_MINUTES).contains(minutes),
                    Trouble("the interval has to be between 5 minutes and 7 days", "间隔要在 5 分钟到 7 天之间")
                );
                ensure!(
                    *most_runs != Some(0) && *most_hours != Some(0),
                    Trouble("a limit has to be at least 1", "上限至少为 1")
                );
                Times::Every(i64::from(*minutes) * MINUTE)
            }
            When::Days { days, hour, minute } => {
                ensure!(
                    !days.is_empty() && days.iter().all(|day| (1..=7).contains(day)),
                    Trouble("choose at least one day", "至少选一天")
                );
                ensure!(*hour < 24 && *minute < 60, Trouble("this is not a time of day", "这不是一个时间"));
                Times::Wall(Cron {
                    minutes: 1 << minute,
                    hours: 1 << hour,
                    days: u64::MAX,
                    months: u64::MAX,
                    weekdays: days.iter().fold(0, |all, day| all | 1 << (day % 7)),
                    either_day: false,
                    fixed: true,
                })
            }
            When::Cron { expression } => Times::Wall(Cron::parse(expression)?),
        };
        Ok(Rule { zone, times })
    }
}

/// The time zone of this name, or this computer's.
pub fn zone(name: &str) -> Result<TimeZone> {
    if name.is_empty() {
        return Ok(TimeZone::system());
    }
    TimeZone::get(name).ok().context(Trouble(
        "there is no such time zone; it is written like Asia/Shanghai",
        "没有这个时区，写法如 Asia/Shanghai",
    ))
}

pub struct Rule {
    pub zone: TimeZone,
    times: Times,
}

enum Times {
    Every(i64),
    Wall(Cron),
}

impl Rule {
    /// The first time later than `after`, for a schedule turned on at `start`.
    pub fn next(&self, start: i64, after: i64) -> Option<i64> {
        match &self.times {
            Times::Every(each) => Some(start + ((after - start).max(0) / each + 1) * each),
            Times::Wall(cron) => {
                let after = after.max(start - 1);
                let mut day = self.date(after)?;
                for _ in 0..MOST_DAYS {
                    if let Some(at) = self.on(cron, day).into_iter().find(|at| *at > after) {
                        return Some(at);
                    }
                    day = day.tomorrow().ok()?;
                }
                None
            }
        }
    }

    /// The last time up to `now` that is later than `since`.
    pub fn latest(&self, start: i64, since: i64, now: i64) -> Option<i64> {
        let latest = match &self.times {
            Times::Every(each) => start + (now - start).max(0) / each * each,
            Times::Wall(cron) => {
                let first = self.date(since)?;
                let mut day = self.date(now)?;
                loop {
                    if let Some(at) = self.on(cron, day).into_iter().rfind(|at| *at <= now) {
                        break at;
                    }
                    if day <= first {
                        return None;
                    }
                    day = day.yesterday().ok()?;
                }
            }
        };
        (latest > since && latest > start - 1).then_some(latest)
    }

    fn date(&self, at: i64) -> Option<Date> {
        Some(self.zone.to_datetime(Timestamp::from_millisecond(at).ok()?).date())
    }

    /// The times of a day in order.
    fn on(&self, cron: &Cron, day: Date) -> Vec<i64> {
        if !cron.is_on(day) {
            return Vec::new();
        }
        // One that is skipped by a clock change comes as much later, one that comes twice counts once.
        let at = |date: Date, hour: i8, minute: i8| {
            let time = date.at(hour, minute, 0, 0);
            self.zone.to_ambiguous_timestamp(time).compatible().ok().map(Timestamp::as_millisecond)
        };
        if cron.fixed {
            let hours = (0..24).filter(|hour| cron.hours >> hour & 1 == 1);
            let minutes = || (0..60).filter(|minute| cron.minutes >> minute & 1 == 1);
            let mut times: Vec<i64> =
                hours.flat_map(|hour| minutes().filter_map(move |minute| at(day, hour, minute))).collect();
            times.sort_unstable();
            times.dedup();
            return times;
        }
        // "Every 15 minutes" means those that pass, also in an hour that comes twice.
        let Some((from, to)) = at(day, 0, 0).zip(day.checked_add(1.day()).ok().and_then(|d| at(d, 0, 0)))
        else {
            return Vec::new();
        };
        (from..to)
            .step_by(MINUTE as usize)
            .filter(|at| {
                let Ok(at) = Timestamp::from_millisecond(*at) else { return false };
                let time = self.zone.to_datetime(at);
                cron.hours >> time.hour() & 1 == 1 && cron.minutes >> time.minute() & 1 == 1
            })
            .collect()
    }
}

/// The values of each field as bits.
struct Cron {
    minutes: u64,
    hours: u64,
    days: u64,
    months: u64,
    /// 0 is Sunday.
    weekdays: u64,
    /// Both day fields are restricted, so a day only has to fit one.
    either_day: bool,
    /// Neither minute nor hour has a star, so each names moments of the day.
    fixed: bool,
}

const MONTHS: [&str; 12] =
    ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];
const WEEKDAYS: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];

impl Cron {
    fn parse(expression: &str) -> Result<Self> {
        let fields: Vec<&str> = expression.split_whitespace().collect();
        let [minute, hour, day, month, weekday] = fields[..] else {
            bail!(Trouble(
                "a cron expression has five parts: minute, hour, day, month, weekday",
                "cron 表达式有五段：分 时 日 月 周"
            ));
        };
        // Going by the text, as cron does: `*/2` doesn't restrict and `1-31` does.
        let restricted = |field: &str| !field.split(',').any(|part| part.starts_with('*'));
        let mut weekdays = parse_field(weekday, 0, 7, &WEEKDAYS, 0)?;
        weekdays |= weekdays >> 7 & 1;
        let cron = Self {
            minutes: parse_field(minute, 0, 59, &[], 0)?,
            hours: parse_field(hour, 0, 23, &[], 0)?,
            days: parse_field(day, 1, 31, &[], 0)?,
            months: parse_field(month, 1, 12, &MONTHS, 1)?,
            weekdays,
            either_day: restricted(day) && restricted(weekday),
            fixed: restricted(minute) && restricted(hour),
        };
        // Such as February 30.
        let start = jiff::civil::date(2024, 1, 1);
        let comes = start.series(1.day()).take(MOST_DAYS).any(|day| cron.is_on(day));
        ensure!(comes, Trouble("this never comes", "这个时间永远不会到"));
        Ok(cron)
    }

    fn is_on(&self, date: Date) -> bool {
        let day = self.days >> date.day() & 1 == 1;
        let weekday = self.weekdays >> date.weekday().to_sunday_zero_offset() & 1 == 1;
        let fits = if self.either_day { day || weekday } else { day && weekday };
        fits && self.months >> date.month() & 1 == 1
    }
}

/// `names` stand for the numbers from `first_name` on.
fn parse_field(field: &str, min: u32, max: u32, names: &[&str], first_name: u32) -> Result<u64> {
    let wrong = || {
        anyhow::Error::from(Trouble(
            "this cron expression can't be read",
            "看不懂这个 cron 表达式",
        ))
        .context(format!("{field:?}"))
    };
    let value = |text: &str| {
        let named = names.iter().position(|name| name.eq_ignore_ascii_case(text));
        let number = || text.bytes().all(|b| b.is_ascii_digit()).then(|| text.parse().ok()).flatten();
        let value = named.map(|at| at as u32 + first_name).or_else(number)?;
        (min..=max).contains(&value).then_some(value)
    };
    let mut all = 0;
    for part in field.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((range, step)) => (range, Some(step)),
            None => (part, None),
        };
        let (from, to) = match range.split_once('-') {
            _ if range == "*" => (min, max),
            Some((from, to)) => value(from).zip(value(to)).ok_or_else(wrong)?,
            None => {
                let from = value(range).ok_or_else(wrong)?;
                // `5/10` goes on from 5.
                (from, if step.is_some() { max } else { from })
            }
        };
        let step: u32 = step.map_or(Some(1), |step| step.parse().ok()).ok_or_else(wrong)?;
        // A larger one would name a single value, never "every 90 minutes".
        if from > to || step == 0 || step > max - min + 1 {
            return Err(wrong());
        }
        all = (from..=to).step_by(step as usize).fold(all, |all, value| all | 1 << value);
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(at: &str) -> i64 {
        at.parse::<Timestamp>().unwrap().as_millisecond()
    }

    fn rule(zone: &str, when: When) -> Rule {
        Schedule { when, timezone: zone.into() }.rule().unwrap()
    }

    fn cron(zone: &str, expression: &str) -> Rule {
        rule(zone, When::Cron { expression: expression.into() })
    }

    /// The next times in UTC.
    fn times(rule: &Rule, after: &str, count: usize) -> Vec<String> {
        let start = ms(after);
        let mut at = start;
        let next = || {
            at = rule.next(start, at)?;
            Some(Timestamp::from_millisecond(at).unwrap().to_string())
        };
        std::iter::from_fn(next).take(count).collect()
    }

    #[test]
    fn a_time_of_day_stays_the_same_when_clocks_change() {
        let daily = |zone: &str, hour, minute| {
            rule(zone, When::Days { days: (1..=7).collect(), hour, minute })
        };
        // New York goes from -5 to -4 on March 14, 2027 and back on November 7.
        assert_eq!(
            times(&daily("America/New_York", 9, 0), "2027-03-13T00:00:00Z", 3),
            ["2027-03-13T14:00:00Z", "2027-03-14T13:00:00Z", "2027-03-15T13:00:00Z"]
        );
        // 2:30 is skipped, so it comes an hour later on the clock, and once.
        assert_eq!(
            times(&daily("America/New_York", 2, 30), "2027-03-14T00:00:00Z", 2),
            ["2027-03-14T07:30:00Z", "2027-03-15T06:30:00Z"]
        );
        // 1:30 comes twice, and counts the first time.
        assert_eq!(
            times(&daily("America/New_York", 1, 30), "2027-11-07T00:00:00Z", 2),
            ["2027-11-07T05:30:00Z", "2027-11-08T06:30:00Z"]
        );
        // Midnight itself is skipped in Santiago.
        assert_eq!(
            times(&daily("America/Santiago", 0, 0), "2027-09-04T12:00:00Z", 2),
            ["2027-09-05T04:00:00Z", "2027-09-06T03:00:00Z"]
        );
        assert_eq!(times(&daily("Asia/Shanghai", 9, 0), "2027-01-01T01:00:00Z", 1), ["2027-01-02T01:00:00Z"]);
    }

    #[test]
    fn what_repeats_goes_on_through_an_hour_that_comes_twice() {
        let half_hours = cron("America/New_York", "*/30 1 * * *");
        assert_eq!(
            times(&half_hours, "2027-11-07T04:59:00Z", 5),
            [
                "2027-11-07T05:00:00Z",
                "2027-11-07T05:30:00Z",
                "2027-11-07T06:00:00Z",
                "2027-11-07T06:30:00Z",
                "2027-11-08T06:00:00Z",
            ]
        );
        let every = rule("America/New_York", When::Every { minutes: 120, most_runs: None, most_hours: None });
        assert_eq!(
            times(&every, "2027-11-07T04:10:00Z", 2),
            ["2027-11-07T06:10:00Z", "2027-11-07T08:10:00Z"]
        );
    }

    #[test]
    fn the_latest_time_is_the_last_one_since_the_one_handled() {
        let weekdays = rule("Asia/Tokyo", When::Days { days: vec![1, 2, 3, 4, 5], hour: 9, minute: 0 });
        let start = ms("2026-12-01T00:30:00Z");
        let latest = |since: &str, now: &str| weekdays.latest(start, ms(since), ms(now));
        // A Sunday: Friday's was the last.
        let friday = ms("2026-12-04T00:00:00Z");
        assert_eq!(latest("2026-12-01T00:30:00Z", "2026-12-06T12:00:00Z"), Some(friday));
        assert_eq!(latest("2026-12-04T00:00:00Z", "2026-12-06T12:00:00Z"), None);
        // Turned on after that day's time.
        assert_eq!(latest("2026-12-01T00:30:00Z", "2026-12-01T23:00:00Z"), None);
    }

    #[test]
    fn cron_expressions_mean_what_they_mean_to_cron() {
        let first = |expression: &str| times(&cron("UTC", expression), "2027-01-01T00:00:00Z", 1).remove(0);
        assert_eq!(first("0 9 * * MON-FRI"), "2027-01-01T09:00:00Z");
        assert_eq!(first("5/20 0 2 1 *"), "2027-01-02T00:05:00Z");
        assert_eq!(first("0 0 29 2 *"), "2028-02-29T00:00:00Z");
        assert_eq!(first("0 0 * * 7"), "2027-01-03T00:00:00Z");
        // Restricted both ways, a day has to fit only one. January 1, 2027 is a Friday.
        assert_eq!(first("30 8 13 * SUN"), "2027-01-03T08:30:00Z");
        assert_eq!(first("30 8 */2 * SUN"), "2027-01-03T08:30:00Z");
        for wrong in [
            "", "* * * *", "* * * * * *", "60 * * * *", "*/90 * * * *", "0 9 * * MO", "0 9 30 2 *",
            "5-1 * * * *", "0x5 * * * *", "1,,2 * * * *", "+5 * * * *", "0 9 * * *;",
        ] {
            let schedule = Schedule { when: When::Cron { expression: wrong.into() }, timezone: "UTC".into() };
            assert!(schedule.rule().is_err(), "{wrong:?}");
        }
        let nowhere = Schedule { when: When::Cron { expression: "0 9 * * *".into() }, timezone: "Mars/Base".into() };
        assert!(nowhere.rule().is_err());
    }
}
