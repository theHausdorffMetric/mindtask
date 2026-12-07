//! The task type and related helpers.

use jiff::ZonedDateTime;
use serde::{Deserialize, Serialize};

use super::id::{ConceptId, TaskId};

/// Workflow state of a task.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    /// Not yet started.
    #[default]
    Todo,
    /// Currently being worked on.
    InProgress,
    /// Finished.
    Done,
}

impl std::fmt::Display for TaskState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Via `f.pad` so width/alignment flags (e.g. `{:<14}`) are honored in tables.
        f.pad(match self {
            Self::Todo => "todo",
            Self::InProgress => "in_progress",
            Self::Done => "done",
        })
    }
}

impl std::str::FromStr for TaskState {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "todo" => Ok(Self::Todo),
            "in_progress" => Ok(Self::InProgress),
            "done" => Ok(Self::Done),
            _ => Err(format!(
                "invalid state '{s}': expected 'todo', 'in_progress', or 'done'"
            )),
        }
    }
}

/// A unit of work that can depend on other tasks and be tagged with concepts.
///
/// Unknown fields are refused on load so a file written by a newer mindtask is
/// rejected rather than read with data silently dropped on the next save.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Task {
    /// Unique identifier.
    pub id: TaskId,
    /// Human-readable name.
    pub name: String,
    /// Optional longer description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Estimated duration in days (matches the `--duration <DAYS>` CLI flag and
    /// the Gantt export, which spans `duration` days).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    /// Current workflow state.
    #[serde(default, alias = "status")]
    pub state: TaskState,
    /// Timezone-aware due date.
    ///
    /// Read leniently: a stored offset that no longer matches its
    /// zone loads by its local time instead of failing the whole file.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_due"
    )]
    pub due: Option<ZonedDateTime>,
    /// Tasks that must complete before this one can start.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depends_on: Vec<TaskId>,
    /// Concepts this task is tagged with.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub concepts: Vec<ConceptId>,
    /// Citations: URI references to pages this task is grounded in — see
    /// [`reference`](super::reference). Relative refs name files relative to
    /// the project file's directory; absolute ones (with a scheme) are kept
    /// verbatim. Insertion order, no duplicates.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<String>,
}

/// Read a stored due date, resolving an offset that contradicts its zone in
/// favour of the zone: the local time is kept and the offset recomputed.
///
/// mindtask writes the offset the zone has at that moment, so a contradiction
/// means the time-zone rules changed since (a country dropped daylight saving
/// time) or the file was edited by hand. A strict read would refuse the whole
/// file, leaving no command to repair it with; this one loads it, `validate`
/// lists the dates whose offset was stale ([`stale_due_offset`]), and the
/// next save writes the corrected offset.
fn lenient_due<'de, D>(deserializer: D) -> std::result::Result<Option<ZonedDateTime>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let Some(text) = Option::<String>::deserialize(deserializer)? else {
        return Ok(None);
    };
    lenient_due_parser()
        .parse_zoned_datetime(&text)
        .map(Some)
        .map_err(serde::de::Error::custom)
}

fn lenient_due_parser() -> jiff::fmt::temporal::DateTimeParser {
    jiff::fmt::temporal::DateTimeParser::new()
        .offset_conflict(jiff::tz::OffsetConflict::AlwaysTimeZone)
}

/// When a stored due date `text` carries an offset its zone does not have at
/// that time, the date as it is read instead (by its local time, the offset
/// recomputed). `None`
/// when the stored text is consistent, or not a due date at all.
pub fn stale_due_offset(text: &str) -> Option<ZonedDateTime> {
    if text.parse::<ZonedDateTime>().is_ok() {
        return None;
    }
    lenient_due_parser().parse_zoned_datetime(text).ok()
}
/// Why a due date could not be read.
#[derive(Debug, thiserror::Error)]
pub enum DueError {
    /// The text looks like a due date of one form but is not valid in it.
    #[error("invalid due date '{input}'")]
    Invalid {
        input: String,
        #[source]
        source: jiff::Error,
    },
    /// The zone to read a local date in does not exist.
    #[error("invalid timezone '{zone}'")]
    Timezone {
        zone: String,
        #[source]
        source: jiff::Error,
    },
    /// The text is none of the accepted forms.
    #[error(
        "invalid due date '{0}': expected format like 2025-03-15, \
         2025-03-15T14:00, 2025-03-15T14:00+01:00, 2025-03-15T13:00Z, or \
         2025-03-15T14:00[America/New_York]"
    )]
    Unrecognised(String),
}

/// Parse a due date string, falling back to the given default timezone
/// if the input doesn't include one.
///
/// Accepted formats:
/// - With a time zone (RFC 9557): `2025-03-15T14:00[America/New_York]`, with
///   or without the offset. The zone must exist, and an offset must be the one
///   the zone has at that time — a contradiction is an error, never resolved
///   by guessing.
/// - An instant, with an offset or `Z`: `2025-03-15T14:00+05:00`,
///   `2025-03-15T09:00Z`. Converted into `default_tz`, so it keeps meaning the
///   same moment.
/// - A local datetime: `2025-03-15T14:00` (in `default_tz`)
/// - A date: `2025-03-15` (midnight in `default_tz`)
pub fn parse_due(input: &str, default_tz: &str) -> Result<ZonedDateTime, DueError> {
    let input = input.trim();
    let invalid = |source| DueError::Invalid {
        input: input.to_string(),
        source,
    };

    // A zone annotation: the zone must exist and agree with any offset.
    if input.contains('[') {
        return input.parse::<ZonedDateTime>().map_err(invalid);
    }

    let tz = jiff::tz::TimeZone::get(default_tz).map_err(|source| DueError::Timezone {
        zone: default_tz.to_string(),
        source,
    })?;

    // An offset or `Z` names an instant; show it in the project's zone.
    if has_offset(input) {
        return input
            .parse::<jiff::Timestamp>()
            .map(|ts| ts.to_zoned_datetime(tz))
            .map_err(invalid);
    }

    if let Ok(dt) = input.parse::<jiff::civil::DateTime>() {
        return dt.to_zoned_datetime(tz).map_err(invalid);
    }
    if let Ok(date) = input.parse::<jiff::civil::Date>() {
        return date.to_zoned_datetime(tz).map_err(invalid);
    }
    Err(DueError::Unrecognised(input.to_string()))
}

/// Whether the time part of `input` carries a UTC offset or `Z`. Without this
/// check a local-datetime parse would accept `14:00+05:00` and silently drop
/// the offset.
fn has_offset(input: &str) -> bool {
    input
        .split_once(['T', 't', ' '])
        .is_some_and(|(_, time)| time.contains(['+', '-', 'Z', 'z']))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_state_serde() {
        assert_eq!(serde_json::to_string(&TaskState::Todo).unwrap(), "\"todo\"");
        assert_eq!(
            serde_json::to_string(&TaskState::InProgress).unwrap(),
            "\"in_progress\""
        );
        assert_eq!(serde_json::to_string(&TaskState::Done).unwrap(), "\"done\"");
    }

    #[test]
    fn task_serde_roundtrip() {
        let task = Task {
            id: TaskId(1),
            name: "Design API".to_string(),
            description: Some("Design the REST API".to_string()),
            duration: Some(2.0),
            state: TaskState::InProgress,
            due: None,
            depends_on: vec![],
            concepts: vec![ConceptId(3)],
            refs: vec![],
        };
        let json = serde_json::to_string_pretty(&task).unwrap();
        let parsed: Task = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.id, task.id);
        assert_eq!(parsed.name, task.name);
        assert_eq!(parsed.state, TaskState::InProgress);
        assert_eq!(parsed.concepts.len(), 1);
    }

    #[test]
    fn task_serde_roundtrip_with_due() {
        let due = parse_due("2025-03-15T14:00", "America/New_York").unwrap();
        let task = Task {
            id: TaskId(1),
            name: "Deploy".to_string(),
            description: None,
            duration: None,
            state: TaskState::Todo,
            due: Some(due),
            depends_on: vec![],
            concepts: vec![],
            refs: vec![],
        };
        let json = serde_json::to_string_pretty(&task).unwrap();
        let parsed: Task = serde_json::from_str(&json).unwrap();
        assert!(parsed.due.is_some());
        assert_eq!(
            parsed.due.unwrap().time_zone().iana_name(),
            Some("America/New_York")
        );
    }

    #[test]
    fn task_skips_empty_vecs() {
        let task = Task {
            id: TaskId(1),
            name: "Simple".to_string(),
            description: None,
            duration: None,
            state: TaskState::Todo,
            due: None,
            depends_on: vec![],
            concepts: vec![],
            refs: vec![],
        };
        let json = serde_json::to_string(&task).unwrap();
        assert!(!json.contains("depends_on"));
        assert!(!json.contains("concepts"));
        assert!(!json.contains("refs"));
        assert!(!json.contains("description"));
        assert!(!json.contains("duration"));
        assert!(!json.contains("due"));
    }

    #[test]
    fn parse_due_with_timezone() {
        let zoned = parse_due("2025-03-15T14:00:00-04:00[America/New_York]", "UTC").unwrap();
        assert_eq!(zoned.time_zone().iana_name(), Some("America/New_York"));
    }

    #[test]
    fn parse_due_datetime_uses_default_tz() {
        let zoned = parse_due("2025-03-15T14:00", "America/New_York").unwrap();
        assert_eq!(zoned.time_zone().iana_name(), Some("America/New_York"));
    }

    #[test]
    fn parse_due_date_only() {
        let zoned = parse_due("2025-03-15", "UTC").unwrap();
        assert_eq!(zoned.time_zone().iana_name(), Some("UTC"));
        assert_eq!(zoned.hour(), 0);
        assert_eq!(zoned.minute(), 0);
    }

    #[test]
    fn parse_due_invalid() {
        assert!(parse_due("not-a-date", "UTC").is_err());
    }

    #[test]
    fn parse_due_offset_is_an_instant_shown_in_the_project_zone() {
        let z = parse_due("2026-12-01T10:00+05:00", "Europe/Zurich").unwrap();
        assert_eq!(z.to_string(), "2026-12-01T06:00:00+01:00[Europe/Zurich]");
        let z = parse_due("2026-12-01T10:00Z", "Europe/Zurich").unwrap();
        assert_eq!(z.to_string(), "2026-12-01T11:00:00+01:00[Europe/Zurich]");
        let z = parse_due(" 2026-12-01T10:00-05 ", "UTC").unwrap();
        assert_eq!(z.to_string(), "2026-12-01T15:00:00+00:00[UTC]");
    }

    #[test]
    fn parse_due_refuses_unknown_zones_and_contradictions() {
        for bad in [
            "2026-12-01T10:00[Europe/Zurch]",
            "2026-12-01T10:00+05:00[Europe/Zurich]",
        ] {
            let err = parse_due(bad, "Europe/Zurich").unwrap_err();
            assert!(
                format!("{err:#}").contains("invalid due date"),
                "{bad}: {err:#}"
            );
        }
    }

    #[test]
    fn parse_due_local_forms_stay_local() {
        let z = parse_due("2026-12-01T10:00", "Europe/Zurich").unwrap();
        assert_eq!(z.to_string(), "2026-12-01T10:00:00+01:00[Europe/Zurich]");
        // A date has no time part, so its dashes are not an offset.
        let z = parse_due("2026-12-01", "Europe/Zurich").unwrap();
        assert_eq!(z.to_string(), "2026-12-01T00:00:00+01:00[Europe/Zurich]");
        let z = parse_due("2026-12-01T10:00-05:00[America/New_York]", "UTC").unwrap();
        assert_eq!(z.time_zone().iana_name(), Some("America/New_York"));
    }

    #[test]
    fn task_state_display_and_parse() {
        for status in [TaskState::Todo, TaskState::InProgress, TaskState::Done] {
            let s = status.to_string();
            let parsed: TaskState = s.parse().unwrap();
            assert_eq!(parsed, status);
        }
    }
}
