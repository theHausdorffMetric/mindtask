//! The clock, and the one rule for comparing a due date with it.
//!
//! A due date is compared by **calendar day in the project's timezone**: a
//! task due on 28 November is due today for the whole of 28 November, and
//! overdue from the first moment of the 29th, whatever time of day the date
//! carries. A stored due date has a time (midnight when only a date was
//! given), but nothing in the views treats the time as a deadline within the
//! day.
//!
//! The current moment is an input, never read inside the library: the CLI
//! takes it from the system clock, or from `--now` so a run can be repeated.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use serde::Serialize;

use crate::model::project::Project;

/// "Now" in the project's timezone, and the calendar day it falls on.
#[derive(Debug, Clone, PartialEq)]
pub struct Today {
    now: ZonedDateTime,
}

impl Today {
    /// The moment `now` seen from `project`'s timezone (UTC when the project
    /// has none, or names one that does not exist).
    pub fn new(now: Timestamp, project: &Project) -> Self {
        let tz = TimeZone::get(project.timezone_or_utc()).unwrap_or(TimeZone::UTC);
        Self {
            now: now.to_zoned_datetime(tz),
        }
    }

    /// The system clock's moment, in `project`'s timezone.
    pub fn system(project: &Project) -> Self {
        Self::new(Timestamp::now(), project)
    }

    /// The current moment, in the project's timezone.
    pub fn now(&self) -> &ZonedDateTime {
        &self.now
    }

    /// Today's date in the project's timezone.
    pub fn date(&self) -> Date {
        self.now.date()
    }

    /// The calendar day `due` falls on, in the project's timezone.
    pub fn due_day(&self, due: &ZonedDateTime) -> Date {
        due.with_time_zone(self.now.time_zone().clone()).date()
    }

    /// Whole days from today to the day `due` falls on: `0` today, `1`
    /// tomorrow, `-3` three days ago.
    pub fn days_until(&self, due: &ZonedDateTime) -> i64 {
        days_between(self.date(), self.due_day(due))
    }

    /// Where `due` stands against today.
    pub fn when(&self, due: &ZonedDateTime) -> DueWhen {
        match self.days_until(due) {
            d if d < 0 => DueWhen::Overdue { days: -d },
            0 => DueWhen::Today,
            d => DueWhen::Upcoming { days: d },
        }
    }

    /// Whether `due` lies on a day before today.
    pub fn is_overdue(&self, due: &ZonedDateTime) -> bool {
        self.days_until(due) < 0
    }
}

/// Whole days from `from` to `to` (negative when `to` is earlier).
pub fn days_between(from: Date, to: Date) -> i64 {
    from.until(to).map_or(0, |span| i64::from(span.get_days()))
}

/// A due date against today, by calendar day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "when", rename_all = "snake_case")]
pub enum DueWhen {
    /// Due on a day before today, `days` days ago.
    Overdue { days: i64 },
    /// Due today.
    Today,
    /// Due `days` days from now.
    Upcoming { days: i64 },
}

impl std::fmt::Display for DueWhen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::Overdue { days: 1 } => f.write_str("overdue by 1 day"),
            Self::Overdue { days } => write!(f, "overdue by {days} days"),
            Self::Today => f.write_str("due today"),
            Self::Upcoming { days: 1 } => f.write_str("due tomorrow"),
            Self::Upcoming { days } => write!(f, "due in {days} days"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::task::parse_due;

    fn project(tz: &str) -> Project {
        let mut p = Project::new();
        p.timezone = Some(tz.into());
        p
    }

    fn at(text: &str, p: &Project) -> Today {
        Today::new(parse_due(text, p.timezone_or_utc()).unwrap().timestamp(), p)
    }

    #[test]
    fn a_task_is_due_today_all_day_and_overdue_from_the_next() {
        let p = project("Europe/Zurich");
        let due = parse_due("2026-11-28T09:00", "Europe/Zurich").unwrap();
        // Later the same day: past the time, still not overdue.
        assert_eq!(at("2026-11-28T23:59", &p).when(&due), DueWhen::Today);
        assert_eq!(at("2026-11-28T00:00", &p).when(&due), DueWhen::Today);
        assert_eq!(
            at("2026-11-29T00:00", &p).when(&due),
            DueWhen::Overdue { days: 1 }
        );
        assert_eq!(
            at("2026-11-25T12:00", &p).when(&due),
            DueWhen::Upcoming { days: 3 }
        );
    }

    #[test]
    fn the_day_is_the_project_zones_day() {
        // 23:30 in New York on the 27th is already the 28th in Zurich.
        let p = project("Europe/Zurich");
        let due = parse_due("2026-11-27T23:30[America/New_York]", "UTC").unwrap();
        let today = at("2026-11-28T12:00", &p);
        assert_eq!(today.due_day(&due).to_string(), "2026-11-28");
        assert_eq!(today.when(&due), DueWhen::Today);
    }

    #[test]
    fn now_is_read_in_the_project_zone() {
        let p = project("Pacific/Auckland");
        let today = Today::new("2026-11-28T12:00Z".parse().unwrap(), &p);
        assert_eq!(today.date().to_string(), "2026-11-29");
    }

    #[test]
    fn an_unknown_zone_falls_back_to_utc() {
        let p = project("Not/AZone");
        let today = Today::new("2026-11-28T23:00Z".parse().unwrap(), &p);
        assert_eq!(today.date().to_string(), "2026-11-28");
    }

    #[test]
    fn display_reads_as_a_phrase() {
        assert_eq!(DueWhen::Overdue { days: 1 }.to_string(), "overdue by 1 day");
        assert_eq!(
            DueWhen::Overdue { days: 4 }.to_string(),
            "overdue by 4 days"
        );
        assert_eq!(DueWhen::Today.to_string(), "due today");
        assert_eq!(DueWhen::Upcoming { days: 1 }.to_string(), "due tomorrow");
        assert_eq!(DueWhen::Upcoming { days: 9 }.to_string(), "due in 9 days");
    }
}
