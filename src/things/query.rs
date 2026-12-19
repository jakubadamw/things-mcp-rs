// Derived from things.py (https://github.com/thingsapi/things.py), version 1.1.0,
// Copyright 2026 Alexander Willner & Michael Belfrage, licensed under the
// Apache License, Version 2.0. A copy of that licence is in LICENSE-APACHE at
// the root of this repository.
//
// This file has been changed from the original: it is a translation of parts
// of things.py from Python to Rust, made in December 2026 for things-mcp.

//! Filters for task queries and their translation to SQL.

use std::{str::FromStr, sync::LazyLock};

use itertools::Itertools;
use jiff::civil::Date;
use regex::Regex;
use rusqlite::types::Value;

use super::{
    Error, Result,
    model::{Start, Status, TaskType},
};

/// Which tasks to read, mirroring the keyword arguments of `things.tasks()`.
///
/// `None` always means "do not filter on this". The defaults match
/// things.py: incomplete tasks that are neither trashed, nor inside a trashed
/// project or heading, nor a repeating template.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskQuery {
    pub kind: Option<TaskType>,
    pub status: Option<Status>,
    pub start: Option<Start>,
    /// UUID of an area.
    pub area: Option<String>,
    /// UUID of a project. Also matches tasks under the project's headings.
    pub project: Option<String>,
    /// UUID of a heading.
    pub heading: Option<String>,
    /// Title of a tag.
    pub tag: Option<String>,
    pub start_date: Option<DateFilter>,
    pub stop_date: Option<DateFilter>,
    pub deadline: Option<DateFilter>,
    /// Whether the task's overdue deadline was dismissed from Today.
    pub deadline_suppressed: Option<bool>,
    pub trashed: Option<bool>,
    /// Whether the project or heading containing the task is trashed.
    pub context_trashed: Option<bool>,
    /// Repeating to-dos are stored as a template from which Things creates
    /// each instance.
    pub is_repeating_template: Option<bool>,
    pub next_instance_start_date: Option<DateFilter>,
    /// Only tasks created within this period before now.
    pub last: Option<Period>,
    /// Matched against title, notes and area title with SQL `LIKE`.
    pub search: Option<String>,
    pub order: Order,
    /// Load checklist items, and the tasks nested in projects and headings.
    pub include_items: bool,
}

impl Default for TaskQuery {
    fn default() -> Self {
        Self {
            kind: None,
            status: Some(Status::Incomplete),
            start: None,
            area: None,
            project: None,
            heading: None,
            tag: None,
            start_date: None,
            stop_date: None,
            deadline: None,
            deadline_suppressed: None,
            trashed: Some(false),
            context_trashed: Some(false),
            is_repeating_template: Some(false),
            next_instance_start_date: None,
            last: None,
            search: None,
            order: Order::Index,
            include_items: false,
        }
    }
}

impl TaskQuery {
    /// To-dos only.
    pub fn todos() -> Self {
        Self {
            kind: Some(TaskType::ToDo),
            ..Self::default()
        }
    }

    /// Projects only.
    pub fn projects() -> Self {
        Self {
            kind: Some(TaskType::Project),
            ..Self::default()
        }
    }

    /// Headings only.
    pub fn headings() -> Self {
        Self {
            kind: Some(TaskType::Heading),
            ..Self::default()
        }
    }
}

/// The column tasks are ordered by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Order {
    #[default]
    Index,
    TodayIndex,
}

impl Order {
    fn column(self) -> &'static str {
        match self {
            Self::Index => r#"TASK."index""#,
            Self::TodayIndex => "TASK.todayIndex",
        }
    }
}

/// A filter on one of a task's dates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateFilter {
    /// Whether the date is set at all.
    IsSet(bool),
    /// Strictly after today.
    Future,
    /// Today or earlier.
    Past,
    Compare(Comparator, Date),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comparator {
    Equal,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
}

impl Comparator {
    fn sql(self) -> &'static str {
        match self {
            Self::Equal => "=",
            Self::Less => "<",
            Self::LessOrEqual => "<=",
            Self::Greater => ">",
            Self::GreaterOrEqual => ">=",
        }
    }
}

impl FromStr for Comparator {
    type Err = ();

    fn from_str(s: &str) -> std::result::Result<Self, ()> {
        match s {
            "" | "=" | "==" => Ok(Self::Equal),
            "<" => Ok(Self::Less),
            "<=" => Ok(Self::LessOrEqual),
            ">" => Ok(Self::Greater),
            ">=" => Ok(Self::GreaterOrEqual),
            _ => Err(()),
        }
    }
}

impl FromStr for DateFilter {
    type Err = String;

    /// Parses `future`, `past`, or an ISO 8601 date optionally prefixed with
    /// a comparison operator, such as `2024-01-15` or `>=2024-01-15`.
    fn from_str(s: &str) -> std::result::Result<Self, String> {
        static DATE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^(=|==|<|<=|>|>=)?(\d{4})-(\d{2})-(\d{2})$").expect("valid regex")
        });

        match s {
            "future" => return Ok(Self::Future),
            "past" => return Ok(Self::Past),
            _ => {}
        }
        let captures = DATE.captures(s).ok_or_else(|| {
            "expected 'future', 'past' or a date such as '2024-01-15', \
             optionally prefixed with =, <, <=, > or >="
                .to_owned()
        })?;
        let comparator = captures
            .get(1)
            .map_or("", |m| m.as_str())
            .parse()
            .expect("the regex only admits known comparators");
        let (year, month, day) = (1..=3)
            .map(|group| captures[group + 1].parse::<i16>().expect("digits"))
            .collect_tuple()
            .expect("three date components");
        let date = Date::new(year, month as i8, day as i8).map_err(|error| error.to_string())?;
        Ok(Self::Compare(comparator, date))
    }
}

/// A look-back period such as `3d`, `2w` or `1y`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Period {
    pub count: u32,
    pub unit: PeriodUnit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeriodUnit {
    Days,
    Weeks,
    Years,
}

impl Period {
    pub fn days(count: u32) -> Self {
        Self {
            count,
            unit: PeriodUnit::Days,
        }
    }

    /// The SQLite date modifier that moves a timestamp back by this period.
    fn modifier(self) -> String {
        match self.unit {
            PeriodUnit::Days => format!("-{} days", self.count),
            PeriodUnit::Weeks => format!("-{} days", u64::from(self.count) * 7),
            PeriodUnit::Years => format!("-{} years", self.count),
        }
    }
}

impl FromStr for Period {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, String> {
        let invalid = || {
            "expected a non-negative integer followed by 'd', 'w' or 'y' \
             for days, weeks or years, such as '3d'"
                .to_owned()
        };
        let unit = match s.chars().next_back().ok_or_else(invalid)? {
            'd' => PeriodUnit::Days,
            'w' => PeriodUnit::Weeks,
            'y' => PeriodUnit::Years,
            _ => return Err(invalid()),
        };
        let digits = &s[..s.len() - 1];
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err(invalid());
        }
        let count = digits.parse().map_err(|_| invalid())?;
        Ok(Self { count, unit })
    }
}

/// Things packs dates into an integer whose binary digits are
/// `YYYYYYYYYYYMMMMDDDDD0000000`.
pub(super) fn encode_things_date(date: Date) -> i64 {
    i64::from(date.year()) << 16 | i64::from(date.month()) << 12 | i64::from(date.day()) << 7
}

pub(super) fn decode_things_date(value: i64) -> Option<String> {
    const YEAR: i64 = 0b111_1111_1111 << 16;
    const MONTH: i64 = 0b1111 << 12;
    const DAY: i64 = 0b1_1111 << 7;

    (value != 0).then(|| {
        format!(
            "{}-{:02}-{:02}",
            (value & YEAR) >> 16,
            (value & MONTH) >> 12,
            (value & DAY) >> 7
        )
    })
}

/// Things stores `0001-01-01` rather than NULL when a repeating template has
/// no next instance, sometimes with stray low bits set, so any date in year 1
/// counts as unset.
pub(super) fn decode_next_instance_date(value: i64) -> Option<String> {
    const FIRST_REAL_DATE: i64 = 2 << 16 | 1 << 12 | 1 << 7;

    (value >= FIRST_REAL_DATE)
        .then(|| decode_things_date(value))
        .flatten()
}

/// Things packs reminder times into an integer whose binary digits are
/// `hhhhhmmmmmm00000000000000000000`.
pub(super) fn decode_things_time(value: i64) -> Option<String> {
    const HOURS: i64 = 0b1_1111 << 26;
    const MINUTES: i64 = 0b11_1111 << 20;

    (value != 0).then(|| {
        format!(
            "{:02}:{:02}",
            (value & HOURS) >> 26,
            (value & MINUTES) >> 20
        )
    })
}

/// A SQL statement together with its positional parameters.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Statement {
    pub sql: String,
    pub parameters: Vec<Value>,
}

/// The `SELECT` shared by every task query. The row mapper in
/// [`super::database`] reads these columns by name.
const SELECT_TASKS: &str = r#"
SELECT DISTINCT
    TASK.uuid,
    TASK.type,
    TASK.trashed,
    TASK.title,
    TASK.status,
    AREA.uuid AS area,
    AREA.title AS area_title,
    PROJECT.uuid AS project,
    PROJECT.title AS project_title,
    HEADING.uuid AS heading,
    HEADING.title AS heading_title,
    TASK.notes,
    TAG.uuid IS NOT NULL AS has_tags,
    TASK.start,
    CHECKLIST_ITEM.uuid IS NOT NULL AS has_checklist,
    TASK.startDate AS start_date,
    TASK.rt1_nextInstanceStartDate AS next_instance_start_date,
    TASK.deadline,
    TASK.reminderTime AS reminder_time,
    datetime(TASK.stopDate, 'unixepoch', 'localtime') AS stop_date,
    datetime(TASK.creationDate, 'unixepoch', 'localtime') AS created,
    datetime(TASK.userModificationDate, 'unixepoch', 'localtime') AS modified,
    TASK."index",
    TASK.todayIndex AS today_index
FROM
    TMTask AS TASK
LEFT OUTER JOIN
    TMTask PROJECT ON TASK.project = PROJECT.uuid
LEFT OUTER JOIN
    TMArea AREA ON TASK.area = AREA.uuid
LEFT OUTER JOIN
    TMTask HEADING ON TASK.heading = HEADING.uuid
LEFT OUTER JOIN
    TMTask PROJECT_OF_HEADING ON HEADING.project = PROJECT_OF_HEADING.uuid
LEFT OUTER JOIN
    TMTaskTag TAGS ON TASK.uuid = TAGS.tasks
LEFT OUTER JOIN
    TMTag TAG ON TAGS.tags = TAG.uuid
LEFT OUTER JOIN
    TMChecklistItem CHECKLIST_ITEM ON TASK.uuid = CHECKLIST_ITEM.task
"#;

/// Collects `AND`-ed conditions and the parameters they bind.
#[derive(Default)]
struct Conditions {
    clauses: Vec<String>,
    parameters: Vec<Value>,
}

impl Conditions {
    fn push(&mut self, clause: impl Into<String>) {
        self.clauses.push(clause.into());
    }

    fn bind(&mut self, clause: impl Into<String>, parameter: impl Into<Value>) {
        self.clauses.push(clause.into());
        self.parameters.push(parameter.into());
    }

    /// Binds one parameter that the clause refers to more than once. The
    /// closure receives the numbered placeholder to use.
    fn bind_shared(&mut self, clause: impl FnOnce(&str) -> String, parameter: impl Into<Value>) {
        let placeholder = format!("?{}", self.parameters.len() + 1);
        self.bind(clause(&placeholder), parameter);
    }

    fn is_set(&mut self, column: &str, set: bool) {
        let not = if set { " NOT" } else { "" };
        self.push(format!("{column} IS{not} NULL"));
    }

    /// Filters a column holding a packed Things date.
    fn things_date(&mut self, column: &str, filter: DateFilter, today: Date) {
        match filter {
            DateFilter::IsSet(set) => self.is_set(column, set),
            DateFilter::Future => self.bind(format!("{column} > ?"), encode_things_date(today)),
            DateFilter::Past => self.bind(format!("{column} <= ?"), encode_things_date(today)),
            DateFilter::Compare(comparator, date) => self.bind(
                format!("{column} {} ?", comparator.sql()),
                encode_things_date(date),
            ),
        }
    }

    /// Filters a column holding seconds since the Unix epoch by its local
    /// calendar date.
    fn unix_time(&mut self, column: &str, filter: DateFilter) {
        let local_date = format!("date({column}, 'unixepoch', 'localtime')");
        match filter {
            DateFilter::IsSet(set) => self.is_set(column, set),
            DateFilter::Future => self.push(format!("{local_date} > date('now', 'localtime')")),
            DateFilter::Past => self.push(format!("{local_date} <= date('now', 'localtime')")),
            DateFilter::Compare(comparator, date) => self.bind(
                format!("{local_date} {} date(?)", comparator.sql()),
                date.to_string(),
            ),
        }
    }

    fn into_statement(self, order: Order) -> Statement {
        let conditions = if self.clauses.is_empty() {
            "TRUE".to_owned()
        } else {
            self.clauses.iter().join("\n    AND ")
        };
        Statement {
            sql: format!(
                "{SELECT_TASKS}WHERE\n    {conditions}\nORDER BY\n    {}",
                order.column()
            ),
            parameters: self.parameters,
        }
    }
}

impl TaskQuery {
    /// Builds the SQL for this query. `today` is the current local date,
    /// against which `Future` and `Past` date filters are resolved.
    pub(super) fn statement(&self, today: Date) -> Statement {
        let mut conditions = Conditions::default();

        if let Some(is_template) = self.is_repeating_template {
            conditions.is_set("TASK.rt1_recurrenceRule", is_template);
        }
        if let Some(trashed) = self.trashed {
            conditions.bind("TASK.trashed = ?", trashed);
        }
        // A task that is not itself trashed disappears from every view but
        // Trash once the project or heading containing it is trashed.
        if let Some(context_trashed) = self.context_trashed {
            for context in ["PROJECT", "PROJECT_OF_HEADING"] {
                conditions.push(if context_trashed {
                    format!("{context}.trashed")
                } else {
                    format!("NOT IFNULL({context}.trashed, 0)")
                });
            }
        }
        if let Some(kind) = self.kind {
            conditions.bind("TASK.type = ?", kind as u8);
        }
        if let Some(start) = self.start {
            conditions.bind("TASK.start = ?", start as u8);
        }
        if let Some(status) = self.status {
            conditions.bind("TASK.status = ?", status as u8);
        }
        if let Some(area) = &self.area {
            conditions.bind("TASK.area = ?", area.clone());
        }
        // A to-do under a heading has no project of its own; its project is
        // the heading's.
        if let Some(project) = &self.project {
            conditions.bind_shared(
                |p| format!("(TASK.project = {p} OR PROJECT_OF_HEADING.uuid = {p})"),
                project.clone(),
            );
        }
        if let Some(heading) = &self.heading {
            conditions.bind("TASK.heading = ?", heading.clone());
        }
        if let Some(suppressed) = self.deadline_suppressed {
            conditions.is_set("TASK.deadlineSuppressionDate", suppressed);
        }
        if let Some(tag) = &self.tag {
            conditions.bind("TAG.title = ?", tag.clone());
        }
        if let Some(filter) = self.start_date {
            conditions.things_date("TASK.startDate", filter, today);
        }
        if let Some(filter) = self.next_instance_start_date {
            conditions.things_date("TASK.rt1_nextInstanceStartDate", filter, today);
        }
        if let Some(filter) = self.stop_date {
            conditions.unix_time("TASK.stopDate", filter);
        }
        if let Some(filter) = self.deadline {
            conditions.things_date("TASK.deadline", filter, today);
        }
        if let Some(period) = self.last {
            conditions.bind(
                "datetime(TASK.creationDate, 'unixepoch') > datetime('now', ?)",
                period.modifier(),
            );
        }
        if let Some(search) = self.search.as_deref().filter(|search| !search.is_empty()) {
            conditions.bind_shared(
                |p| format!("(TASK.title LIKE {p} OR TASK.notes LIKE {p} OR AREA.title LIKE {p})"),
                format!("%{search}%"),
            );
        }

        conditions.into_statement(self.order)
    }
}

/// The SQL that reads a single task, whatever its status or trash state.
pub(super) fn task_by_uuid(uuid: &str) -> Statement {
    let mut conditions = Conditions::default();
    conditions.bind("TASK.uuid = ?", uuid.to_owned());
    conditions.into_statement(Order::Index)
}

/// Parses a tool argument into a query filter, naming the offending
/// parameter on failure.
pub fn parse_argument<T>(parameter: &'static str, value: &str) -> Result<T>
where
    T: FromStr,
    T::Err: ToString,
{
    value
        .parse()
        .map_err(|error: T::Err| Error::InvalidArgument {
            parameter,
            value: value.to_owned(),
            reason: error.to_string(),
        })
}

/// Parses one of an enum's names, listing the valid ones on failure.
pub fn parse_variant<T>(parameter: &'static str, value: &str) -> Result<T>
where
    T: FromStr + strum::VariantNames,
{
    value.parse().map_err(|_| Error::InvalidArgument {
        parameter,
        value: value.to_owned(),
        reason: format!("expected one of: {}", T::VARIANTS.iter().join(", ")),
    })
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    #[test]
    fn things_dates_round_trip() {
        // 2021-03-28 is the worked example in the things.py documentation.
        assert_eq!(encode_things_date(date(2021, 3, 28)), 132_464_128);
        assert_eq!(
            decode_things_date(132_464_128).as_deref(),
            Some("2021-03-28")
        );
        assert_eq!(decode_things_date(0), None);
    }

    #[test]
    fn things_time_decodes_hours_and_minutes() {
        assert_eq!(decode_things_time(840_957_952).as_deref(), Some("12:34"));
        assert_eq!(decode_things_time(0), None);
    }

    #[test]
    fn next_instance_date_in_year_one_is_unset() {
        assert_eq!(decode_next_instance_date(69_760), None);
        assert_eq!(decode_next_instance_date(69_769), None);
        assert_eq!(
            decode_next_instance_date(encode_things_date(date(2030, 1, 2))).as_deref(),
            Some("2030-01-02")
        );
    }

    #[rstest]
    #[case("future", DateFilter::Future)]
    #[case("past", DateFilter::Past)]
    #[case(
        "2024-01-15",
        DateFilter::Compare(Comparator::Equal, date(2024, 1, 15))
    )]
    #[case(
        "=2024-01-15",
        DateFilter::Compare(Comparator::Equal, date(2024, 1, 15))
    )]
    #[case(
        "==2024-01-15",
        DateFilter::Compare(Comparator::Equal, date(2024, 1, 15))
    )]
    #[case(
        "<2024-01-15",
        DateFilter::Compare(Comparator::Less, date(2024, 1, 15))
    )]
    #[case(
        "<=2024-01-15",
        DateFilter::Compare(Comparator::LessOrEqual, date(2024, 1, 15))
    )]
    #[case(
        ">2024-01-15",
        DateFilter::Compare(Comparator::Greater, date(2024, 1, 15))
    )]
    #[case(
        ">=2024-01-15",
        DateFilter::Compare(Comparator::GreaterOrEqual, date(2024, 1, 15))
    )]
    fn date_filter_parses(#[case] input: &str, #[case] expected: DateFilter) {
        assert_eq!(input.parse::<DateFilter>(), Ok(expected));
    }

    #[rstest]
    #[case("")]
    #[case("tomorrow")]
    #[case("2024-1-15")]
    #[case("!=2024-01-15")]
    #[case("2024-02-30")]
    #[case("2024-13-01")]
    fn date_filter_rejects(#[case] input: &str) {
        assert!(input.parse::<DateFilter>().is_err(), "{input:?}");
    }

    #[rstest]
    #[case("3d", "-3 days")]
    #[case("2w", "-14 days")]
    #[case("1y", "-1 years")]
    #[case("0d", "-0 days")]
    fn period_parses(#[case] input: &str, #[case] modifier: &str) {
        assert_eq!(input.parse::<Period>().unwrap().modifier(), modifier);
    }

    #[rstest]
    #[case("")]
    #[case("d")]
    #[case("3")]
    #[case("3m")]
    #[case("-3d")]
    #[case("three days")]
    fn period_rejects(#[case] input: &str) {
        assert!(input.parse::<Period>().is_err(), "{input:?}");
    }

    #[test]
    fn default_query_hides_trashed_completed_and_templates() {
        let statement = TaskQuery::default().statement(date(2024, 1, 15));

        assert!(statement.sql.contains("TASK.rt1_recurrenceRule IS NULL"));
        assert!(statement.sql.contains("TASK.trashed = ?"));
        assert!(statement.sql.contains("NOT IFNULL(PROJECT.trashed, 0)"));
        assert!(
            statement
                .sql
                .contains("NOT IFNULL(PROJECT_OF_HEADING.trashed, 0)")
        );
        assert!(statement.sql.contains("TASK.status = ?"));
        assert_eq!(
            statement.parameters,
            vec![Value::Integer(0), Value::Integer(0)]
        );
    }

    #[test]
    fn user_supplied_strings_are_bound_not_interpolated() {
        let hostile = "'; DROP TABLE TMTask; --";
        let query = TaskQuery {
            project: Some(hostile.to_owned()),
            tag: Some(hostile.to_owned()),
            search: Some(hostile.to_owned()),
            ..TaskQuery::default()
        };

        let statement = query.statement(date(2024, 1, 15));

        assert!(!statement.sql.contains("DROP TABLE"));
        assert!(
            statement
                .parameters
                .contains(&Value::Text(hostile.to_owned()))
        );
        assert!(
            statement
                .parameters
                .contains(&Value::Text(format!("%{hostile}%")))
        );
    }

    #[test]
    fn relative_date_filters_resolve_against_today() {
        let query = TaskQuery {
            start_date: Some(DateFilter::Past),
            status: None,
            trashed: None,
            ..TaskQuery::default()
        };

        let statement = query.statement(date(2021, 3, 28));

        assert!(statement.sql.contains("TASK.startDate <= ?"));
        assert_eq!(statement.parameters, vec![Value::Integer(132_464_128)]);
    }
}
