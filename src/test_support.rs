//! Scaffolding for tests: throwaway Things databases, and a stand-in for the
//! Things app that records what it is asked to do.

use std::{
    cell::Cell,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use jiff::{SignedDuration, Timestamp, civil::Date};
use rusqlite::{Connection, named_params, params};
use tempfile::TempDir;

use crate::{
    app::{self, ThingsApp},
    things::{Database, Start, Status, Task, TaskType},
};

/// The schema of the tables the server reads, as Things defines them.
const SCHEMA: &str = include_str!("../tests/fixtures/schema.sql");

/// The token the fixture's settings row carries.
pub const AUTH_TOKEN: &str = "test-auth-token";

/// A Things database in a temporary directory, deleted when dropped.
pub struct Fixture {
    directory: TempDir,
    connection: Connection,
    next_index: Cell<i64>,
}

impl Fixture {
    pub fn new() -> Self {
        let directory = TempDir::new().expect("temporary directory");
        let connection = Connection::open(directory.path().join("main.sqlite")).expect("database");
        connection.execute_batch(SCHEMA).expect("schema");
        Self {
            directory,
            connection,
            next_index: Cell::new(0),
        }
    }

    pub fn path(&self) -> PathBuf {
        self.directory.path().join("main.sqlite")
    }

    /// A fresh read-only connection, as the server opens for each tool call.
    pub fn database(&self) -> Database {
        Database::open(self.path()).expect("fixture database opens")
    }

    /// Runs arbitrary SQL, for the cases the helpers below do not cover.
    pub fn execute(&self, sql: &str) -> &Self {
        self.connection.execute_batch(sql).expect("valid SQL");
        self
    }

    fn next_index(&self) -> i64 {
        let index = self.next_index.get();
        self.next_index.set(index + 1);
        index
    }

    /// Inserts a to-do, project or heading. Rows are ordered as inserted
    /// unless they set an index themselves.
    pub fn task(&self, row: TaskRow) -> &Self {
        let index = row.index.unwrap_or_else(|| self.next_index());
        self.connection
            .execute(
                r#"INSERT INTO TMTask (
                       uuid, creationDate, userModificationDate, type, status, stopDate, trashed,
                       title, notes, start, startDate, reminderTime, deadline,
                       deadlineSuppressionDate, "index", todayIndex, area, project, heading,
                       rt1_recurrenceRule, rt1_nextInstanceStartDate
                   ) VALUES (
                       :uuid, :created, :modified, :type, :status, :stopped, :trashed,
                       :title, :notes, :start, :start_date, :reminder, :deadline,
                       :deadline_suppressed, :index, :today_index, :area, :project, :heading,
                       :recurrence_rule, :next_instance
                   )"#,
                named_params! {
                    ":uuid": row.uuid,
                    ":created": row.created,
                    ":modified": row.modified,
                    ":type": row.kind as u8,
                    ":status": row.status as u8,
                    ":stopped": row.stopped,
                    ":trashed": row.trashed,
                    ":title": row.title,
                    ":notes": row.notes,
                    ":start": row.start as u8,
                    ":start_date": row.start_date.map(things_date),
                    ":reminder": row.reminder.map(|(hours, minutes)| hours << 26 | minutes << 20),
                    ":deadline": row.deadline.map(things_date),
                    ":deadline_suppressed": row.deadline_suppressed.then_some(1),
                    ":index": index,
                    ":today_index": row.today_index,
                    ":area": row.area,
                    ":project": row.project,
                    ":heading": row.heading,
                    ":recurrence_rule": row.next_instance.map(|_| b"rule".to_vec()),
                    ":next_instance": row.next_instance.map(things_date),
                },
            )
            .expect("task inserts");
        self
    }

    pub fn area(&self, uuid: &str, title: &str) -> &Self {
        self.connection
            .execute(
                r#"INSERT INTO TMArea (uuid, title, visible, "index") VALUES (?, ?, 1, ?)"#,
                params![uuid, title, self.next_index()],
            )
            .expect("area inserts");
        self
    }

    /// Inserts a tag whose UUID is its title prefixed with `tag-`.
    pub fn tag(&self, title: &str) -> &Self {
        self.tag_with_shortcut(title, None)
    }

    pub fn tag_with_shortcut(&self, title: &str, shortcut: Option<&str>) -> &Self {
        self.connection
            .execute(
                r#"INSERT INTO TMTag (uuid, title, shortcut, "index") VALUES (?, ?, ?, ?)"#,
                params![format!("tag-{title}"), title, shortcut, self.next_index()],
            )
            .expect("tag inserts");
        self
    }

    /// Applies existing tags, by title, to a task.
    pub fn tag_task(&self, task: &str, tags: &[&str]) -> &Self {
        for tag in tags {
            self.connection
                .execute(
                    "INSERT INTO TMTaskTag (tasks, tags) VALUES (?, ?)",
                    params![task, format!("tag-{tag}")],
                )
                .expect("task tag inserts");
        }
        self
    }

    /// Applies existing tags, by title, to an area.
    pub fn tag_area(&self, area: &str, tags: &[&str]) -> &Self {
        for tag in tags {
            self.connection
                .execute(
                    "INSERT INTO TMAreaTag (areas, tags) VALUES (?, ?)",
                    params![area, format!("tag-{tag}")],
                )
                .expect("area tag inserts");
        }
        self
    }

    /// Appends items to a to-do's checklist.
    pub fn checklist(&self, task: &str, items: &[(&str, Status)]) -> &Self {
        for (title, status) in items {
            let index = self.next_index();
            self.connection
                .execute(
                    r#"INSERT INTO TMChecklistItem
                           (uuid, title, status, "index", task, creationDate, userModificationDate)
                       VALUES (?, ?, ?, ?, ?, ?, ?)"#,
                    params![
                        format!("{task}-item-{index}"),
                        title,
                        *status as u8,
                        index,
                        task,
                        days_ago(2.0),
                        days_ago(1.0),
                    ],
                )
                .expect("checklist item inserts");
        }
        self
    }

    /// Removes the URL scheme token, as when Things URLs are disabled.
    pub fn without_auth_token(&self) -> &Self {
        self.execute("UPDATE TMSettings SET uriSchemeAuthenticationToken = NULL")
    }
}

/// A row of `TMTask` to insert. Starts as an incomplete Anytime item.
#[derive(Debug, Clone)]
pub struct TaskRow {
    uuid: String,
    kind: TaskType,
    title: String,
    notes: String,
    status: Status,
    start: Start,
    trashed: bool,
    created: Option<f64>,
    modified: Option<f64>,
    stopped: Option<f64>,
    start_date: Option<Date>,
    deadline: Option<Date>,
    deadline_suppressed: bool,
    reminder: Option<(i64, i64)>,
    next_instance: Option<Date>,
    index: Option<i64>,
    today_index: i64,
    area: Option<String>,
    project: Option<String>,
    heading: Option<String>,
}

impl TaskRow {
    fn new(kind: TaskType, uuid: &str, title: &str) -> Self {
        Self {
            uuid: uuid.to_owned(),
            kind,
            title: title.to_owned(),
            notes: String::new(),
            status: Status::Incomplete,
            start: Start::Anytime,
            trashed: false,
            created: None,
            modified: None,
            stopped: None,
            start_date: None,
            deadline: None,
            deadline_suppressed: false,
            reminder: None,
            next_instance: None,
            index: None,
            today_index: 0,
            area: None,
            project: None,
            heading: None,
        }
    }

    pub fn todo(uuid: &str, title: &str) -> Self {
        Self::new(TaskType::ToDo, uuid, title)
    }

    pub fn project(uuid: &str, title: &str) -> Self {
        Self::new(TaskType::Project, uuid, title)
    }

    /// A heading within `project`.
    pub fn heading(uuid: &str, title: &str, project: &str) -> Self {
        Self::new(TaskType::Heading, uuid, title).in_project(project)
    }

    pub fn notes(mut self, notes: &str) -> Self {
        self.notes = notes.to_owned();
        self
    }

    pub fn start(mut self, start: Start) -> Self {
        self.start = start;
        self
    }

    pub fn trashed(mut self) -> Self {
        self.trashed = true;
        self
    }

    /// Marks the task completed at the given time.
    pub fn completed(mut self, at: f64) -> Self {
        self.status = Status::Completed;
        self.stopped = Some(at);
        self
    }

    /// Marks the task canceled at the given time.
    pub fn canceled(mut self, at: f64) -> Self {
        self.status = Status::Canceled;
        self.stopped = Some(at);
        self
    }

    pub fn created(mut self, at: f64) -> Self {
        self.created = Some(at);
        self
    }

    pub fn modified(mut self, at: f64) -> Self {
        self.modified = Some(at);
        self
    }

    pub fn start_date(mut self, date: Date) -> Self {
        self.start_date = Some(date);
        self
    }

    pub fn deadline(mut self, date: Date) -> Self {
        self.deadline = Some(date);
        self
    }

    /// Marks an overdue deadline as dismissed from Today.
    pub fn deadline_suppressed(mut self) -> Self {
        self.deadline_suppressed = true;
        self
    }

    pub fn reminder(mut self, hours: i64, minutes: i64) -> Self {
        self.reminder = Some((hours, minutes));
        self
    }

    /// Makes the task a repeating template whose next instance starts on `date`.
    pub fn repeating(mut self, date: Date) -> Self {
        self.next_instance = Some(date);
        self
    }

    pub fn index(mut self, index: i64) -> Self {
        self.index = Some(index);
        self
    }

    pub fn today_index(mut self, index: i64) -> Self {
        self.today_index = index;
        self
    }

    pub fn in_area(mut self, area: &str) -> Self {
        self.area = Some(area.to_owned());
        self
    }

    pub fn in_project(mut self, project: &str) -> Self {
        self.project = Some(project.to_owned());
        self
    }

    pub fn under_heading(mut self, heading: &str) -> Self {
        self.heading = Some(heading.to_owned());
        self
    }
}

fn things_date(date: Date) -> i64 {
    i64::from(date.year()) << 16 | i64::from(date.month()) << 12 | i64::from(date.day()) << 7
}

/// The Unix time `days` days before now.
pub fn days_ago(days: f64) -> f64 {
    Timestamp::now().as_second() as f64 - days * 86_400.0
}

/// The local date `days` days from today; negative for the past.
pub fn days_from_today(days: i64) -> Date {
    jiff::ZonedDateTime::now()
        .date()
        .checked_add(SignedDuration::from_hours(24 * days))
        .expect("date in range")
}

/// A bare to-do as the database layer would return it, for tests that format
/// tasks without reading them from a database.
pub fn bare_task(kind: TaskType, uuid: &str, title: &str) -> Task {
    Task {
        uuid: uuid.to_owned(),
        kind,
        trashed: false,
        title: title.to_owned(),
        status: None,
        area: None,
        area_title: None,
        project: None,
        project_title: None,
        heading: None,
        heading_title: None,
        notes: None,
        tags: Vec::new(),
        start: None,
        checklist: None,
        start_date: None,
        next_instance_start_date: None,
        deadline: None,
        reminder_time: None,
        stop_date: None,
        created: None,
        modified: None,
        index: None,
        today_index: None,
        items: None,
    }
}

/// What a [`RecordingApp`] was asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    OpenUrl(String),
    RunAppleScript(String),
}

/// A stand-in for the Things app that records requests instead of acting.
#[derive(Debug, Default)]
pub struct RecordingApp {
    actions: Mutex<Vec<Action>>,
}

impl RecordingApp {
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    pub fn actions(&self) -> Vec<Action> {
        self.actions.lock().expect("lock").clone()
    }

    /// The URLs opened so far.
    pub fn urls(&self) -> Vec<String> {
        self.actions()
            .into_iter()
            .filter_map(|action| match action {
                Action::OpenUrl(url) => Some(url),
                Action::RunAppleScript(_) => None,
            })
            .collect()
    }
}

impl ThingsApp for RecordingApp {
    fn open_url(&self, url: &str) -> app::Result<()> {
        self.actions
            .lock()
            .expect("lock")
            .push(Action::OpenUrl(url.to_owned()));
        Ok(())
    }

    fn run_applescript(&self, script: &str) -> app::Result<String> {
        self.actions
            .lock()
            .expect("lock")
            .push(Action::RunAppleScript(script.to_owned()));
        Ok("new-area-uuid".to_owned())
    }
}
