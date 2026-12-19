// Derived from things.py (https://github.com/thingsapi/things.py), version 1.1.0,
// Copyright 2026 Alexander Willner & Michael Belfrage, licensed under the
// Apache License, Version 2.0. A copy of that licence is in LICENSE-APACHE at
// the root of this repository.
//
// This file has been changed from the original: it is a translation of parts
// of things.py from Python to Rust, made in December 2026 for things-mcp.

//! Read-only access to the Things SQLite database.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

use itertools::Itertools;
use jiff::{ZonedDateTime, civil::Date};
use monostate::MustBe;
use rusqlite::{Connection, OpenFlags, Row, params, params_from_iter};

use super::{
    Error, Result,
    model::{Area, Checklist, ChecklistItem, Item, Start, Status, Tag, Task, TaskType},
    query::{
        DateFilter, Order, Period, Statement, TaskQuery, decode_next_instance_date,
        decode_things_date, decode_things_time, task_by_uuid,
    },
};

/// Environment variable that overrides the database location.
pub const DATABASE_PATH_VARIABLE: &str = "THINGSDB";

/// Since Things 3.12.6 the data lives in a group container.
const GROUP_CONTAINER: &str = "Library/Group Containers/JLMPQHK86H.com.culturedcode.ThingsMac";
/// Since Things 3.17.4 the database sits in a per-account `ThingsData-*` folder.
const CURRENT_DATABASE: &str = "ThingsData-*/Things Database.thingsdatabase/main.sqlite";
const LEGACY_DATABASE: &str = "Things Database.thingsdatabase/main.sqlite";

/// Oldest schema this crate understands, introduced with Things 3.17.4.
const MINIMUM_DATABASE_VERSION: u64 = 22;

/// Row of `TMSettings` holding the URL scheme authentication token.
const SETTINGS_UUID: &str = "RhAzEf6qDxCD5PmnZVtBZR";

/// Locates the database: `$THINGSDB` if set, otherwise wherever the Things
/// app keeps it.
pub fn default_database_path() -> Result<PathBuf> {
    if let Some(path) = env::var_os(DATABASE_PATH_VARIABLE).filter(|path| !path.is_empty()) {
        return Ok(path.into());
    }

    let home = env::home_dir().ok_or(Error::NoHomeDirectory)?;
    let container = home.join(GROUP_CONTAINER);

    let pattern = format!(
        "{}/{CURRENT_DATABASE}",
        glob::Pattern::escape(&container.to_string_lossy())
    );
    let current = glob::glob(&pattern)
        .ok()
        .and_then(|mut paths| paths.find_map(std::result::Result::ok));
    if let Some(path) = current {
        return Ok(path);
    }

    // Globbing hides permission errors. Listing the container surfaces them,
    // which is what happens when the host application lacks Full Disk Access.
    fs::read_dir(&container).map_err(|source| Error::Inaccessible {
        path: container.clone(),
        source,
    })?;

    Ok(container.join(LEGACY_DATABASE))
}

/// A read-only connection to a Things database.
pub struct Database {
    connection: Connection,
}

impl Database {
    /// Opens the database at `path`, refusing schemas older than Things 3.17.4.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let connection = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|source| Error::Open {
            path: path.to_owned(),
            source,
        })?;
        let database = Self { connection };

        let version = database.version().map_err(|error| match error {
            Error::Sqlite(source) => Error::Open {
                path: path.to_owned(),
                source,
            },
            other => other,
        })?;
        if version < MINIMUM_DATABASE_VERSION {
            return Err(Error::UnsupportedVersion(version));
        }
        Ok(database)
    }

    /// Opens the database found by [`default_database_path`].
    pub fn open_default() -> Result<Self> {
        Self::open(default_database_path()?)
    }

    /// The schema version recorded by Things.
    pub fn version(&self) -> Result<u64> {
        let value: String = self.connection.query_row(
            "SELECT value FROM Meta WHERE key = 'databaseVersion'",
            [],
            |row| row.get(0),
        )?;
        plist::from_bytes(value.as_bytes()).map_err(Error::MalformedVersion)
    }

    /// The token Things requires for URL commands that modify existing data,
    /// if the user has enabled Things URLs.
    pub fn auth_token(&self) -> Result<Option<String>> {
        let token: Option<String> = self.connection.query_row(
            "SELECT uriSchemeAuthenticationToken FROM TMSettings WHERE uuid = ?",
            [SETTINGS_UUID],
            |row| row.get(0),
        )?;
        Ok(token.filter(|token| !token.is_empty()))
    }

    // ------------------------------------------------------------------
    // Tasks
    // ------------------------------------------------------------------

    /// Reads the tasks matching `query`, in its order.
    pub fn tasks(&self, query: &TaskQuery) -> Result<Vec<Task>> {
        self.validate(query)?;
        let rows = self.task_rows(&query.statement(today()))?;
        rows.into_iter()
            .map(|row| self.complete_task(row, query.include_items))
            .try_collect()
    }

    /// Counts the tasks matching `query` without reading them.
    pub fn count_tasks(&self, query: &TaskQuery) -> Result<usize> {
        self.validate(query)?;
        let Statement { sql, parameters } = query.statement(today());
        let count: i64 = self.connection.query_row(
            &format!("SELECT COUNT(uuid) FROM ({sql})"),
            params_from_iter(parameters),
            |row| row.get(0),
        )?;
        Ok(usize::try_from(count).unwrap_or_default())
    }

    /// Reads one task by UUID, whatever its status or trash state. Its tags
    /// are loaded; its checklist and nested tasks are not.
    pub fn task(&self, uuid: &str) -> Result<Option<Task>> {
        self.task_rows(&task_by_uuid(uuid))?
            .into_iter()
            .next()
            .map(|row| self.complete_task(row, false))
            .transpose()
    }

    /// Finds a task, area or tag by UUID.
    pub fn get(&self, uuid: &str) -> Result<Option<Item>> {
        if let Some(task) = self.task(uuid)? {
            return Ok(Some(Item::Task(Box::new(task))));
        }
        if let Some(area) = self.area(uuid)? {
            return Ok(Some(Item::Area(area)));
        }
        Ok(self
            .tags()?
            .into_iter()
            .find(|tag| tag.uuid == uuid)
            .map(Item::Tag))
    }

    /// The Inbox, with checklists.
    pub fn inbox(&self) -> Result<Vec<Task>> {
        self.tasks(&TaskQuery {
            start: Some(Start::Inbox),
            include_items: true,
            ..TaskQuery::default()
        })
    }

    /// What the Today list would show were Things opened right now.
    ///
    /// The database reflects the app's state when it last ran, so besides the
    /// tasks already in Today this predicts the ones Things would add: tasks
    /// scheduled for a day that has since arrived, and tasks whose deadline
    /// has. Repeating to-dos are not predicted.
    pub fn today(&self) -> Result<Vec<Task>> {
        let confirmed = self.tasks(&TaskQuery {
            start_date: Some(DateFilter::IsSet(true)),
            start: Some(Start::Anytime),
            order: Order::TodayIndex,
            include_items: true,
            ..TaskQuery::default()
        })?;
        let newly_scheduled = self.tasks(&TaskQuery {
            start_date: Some(DateFilter::Past),
            start: Some(Start::Someday),
            order: Order::TodayIndex,
            include_items: true,
            ..TaskQuery::default()
        })?;
        let newly_overdue = self.tasks(&TaskQuery {
            start_date: Some(DateFilter::IsSet(false)),
            deadline: Some(DateFilter::Past),
            deadline_suppressed: Some(false),
            include_items: true,
            ..TaskQuery::default()
        })?;

        Ok(confirmed
            .into_iter()
            .chain(newly_scheduled)
            .chain(newly_overdue)
            .sorted_by_cached_key(|task| {
                (
                    task.today_index.unwrap_or_default(),
                    task.start_date.clone().unwrap_or_default(),
                )
            })
            .collect())
    }

    /// Scheduled tasks and repeating to-dos, soonest first.
    pub fn upcoming(&self) -> Result<Vec<Task>> {
        let scheduled = self.tasks(&TaskQuery {
            start_date: Some(DateFilter::Future),
            start: Some(Start::Someday),
            include_items: true,
            ..TaskQuery::default()
        })?;
        let repeating = self.tasks(&TaskQuery {
            is_repeating_template: Some(true),
            next_instance_start_date: Some(DateFilter::Future),
            start: Some(Start::Someday),
            include_items: true,
            ..TaskQuery::default()
        })?;

        Ok(scheduled
            .into_iter()
            .chain(repeating)
            .sorted_by_cached_key(|task| {
                (
                    task.start_date
                        .clone()
                        .or_else(|| task.next_instance_start_date.clone()),
                    task.today_index,
                    task.index,
                )
            })
            .collect())
    }

    /// The Anytime list, with checklists and nested tasks.
    pub fn anytime(&self) -> Result<Vec<Task>> {
        self.tasks(&TaskQuery {
            start: Some(Start::Anytime),
            include_items: true,
            ..TaskQuery::default()
        })
    }

    /// The Someday list, with checklists and nested tasks.
    pub fn someday(&self) -> Result<Vec<Task>> {
        self.tasks(&TaskQuery {
            start_date: Some(DateFilter::IsSet(false)),
            start: Some(Start::Someday),
            include_items: true,
            ..TaskQuery::default()
        })
    }

    /// The Trash, with checklists and nested tasks.
    pub fn trash(&self) -> Result<Vec<Task>> {
        self.tasks(&TaskQuery {
            trashed: Some(true),
            context_trashed: None,
            status: None,
            include_items: true,
            ..TaskQuery::default()
        })
    }

    /// Incomplete tasks created within `period`, newest first.
    pub fn last(&self, period: Period) -> Result<Vec<Task>> {
        let mut tasks = self.tasks(&TaskQuery {
            last: Some(period),
            include_items: true,
            ..TaskQuery::default()
        })?;
        tasks.sort_by(|a, b| b.created.cmp(&a.created));
        Ok(tasks)
    }

    // ------------------------------------------------------------------
    // Areas and tags
    // ------------------------------------------------------------------

    /// Every area, in sidebar order.
    pub fn areas(&self) -> Result<Vec<Area>> {
        self.area_rows(None)
    }

    /// One area by UUID.
    pub fn area(&self, uuid: &str) -> Result<Option<Area>> {
        Ok(self.area_rows(Some(uuid))?.into_iter().next())
    }

    /// Every tag, in tag order.
    pub fn tags(&self) -> Result<Vec<Tag>> {
        let mut statement = self
            .connection
            .prepare_cached(r#"SELECT uuid, title, shortcut FROM TMTag ORDER BY "index""#)?;
        let tags = statement
            .query_map([], |row| {
                Ok(Tag {
                    uuid: row.get("uuid")?,
                    kind: MustBe!("tag"),
                    title: row.get::<_, Option<String>>("title")?.unwrap_or_default(),
                    shortcut: row.get("shortcut")?,
                })
            })?
            .try_collect()?;
        Ok(tags)
    }

    // ------------------------------------------------------------------
    // Internals
    // ------------------------------------------------------------------

    /// things.py rejects unknown tag titles instead of returning nothing, so
    /// that a typo is not mistaken for an unused tag.
    fn validate(&self, query: &TaskQuery) -> Result<()> {
        let Some(tag) = &query.tag else {
            return Ok(());
        };
        let known = self.tags()?.into_iter().map(|tag| tag.title).collect_vec();
        if known.contains(tag) {
            Ok(())
        } else {
            Err(Error::UnknownTag {
                tag: tag.clone(),
                known,
            })
        }
    }

    fn task_rows(&self, statement: &Statement) -> Result<Vec<TaskRow>> {
        let mut prepared = self.connection.prepare_cached(&statement.sql)?;
        let rows = prepared
            .query_map(params_from_iter(&statement.parameters), TaskRow::read)?
            .try_collect()?;
        Ok(rows)
    }

    /// Fills in what the task query only flags: tags, the checklist, and the
    /// tasks nested in a project or heading.
    fn complete_task(&self, row: TaskRow, include_items: bool) -> Result<Task> {
        let TaskRow {
            mut task,
            has_tags,
            has_checklist,
        } = row;

        if has_tags {
            task.tags = self.tags_of_task(&task.uuid)?;
        }
        if has_checklist {
            task.checklist = Some(Checklist::NotLoaded);
        }
        if !include_items {
            return Ok(task);
        }

        match task.kind {
            TaskType::ToDo => {
                if has_checklist {
                    task.checklist = Some(Checklist::Items(self.checklist_items(&task.uuid)?));
                }
            }
            TaskType::Project => {
                let mut items = self.tasks(&TaskQuery {
                    project: Some(task.uuid.clone()),
                    context_trashed: None,
                    include_items: true,
                    ..TaskQuery::default()
                })?;
                // In the app, to-dos without a heading come before headings.
                items.sort_by_key(|item| item.kind != TaskType::ToDo);
                task.items = Some(items);
            }
            TaskType::Heading => {
                task.items = Some(self.tasks(&TaskQuery {
                    heading: Some(task.uuid.clone()),
                    context_trashed: None,
                    include_items: true,
                    ..TaskQuery::todos()
                })?);
            }
        }
        Ok(task)
    }

    fn tags_of_task(&self, uuid: &str) -> Result<Vec<String>> {
        self.titles(
            r#"SELECT TAG.title
               FROM TMTaskTag AS TASK_TAG
               LEFT OUTER JOIN TMTag TAG ON TAG.uuid = TASK_TAG.tags
               WHERE TASK_TAG.tasks = ?
               ORDER BY TAG."index""#,
            uuid,
        )
    }

    fn tags_of_area(&self, uuid: &str) -> Result<Vec<String>> {
        self.titles(
            r#"SELECT TAG.title
               FROM TMAreaTag AS AREA_TAG
               LEFT OUTER JOIN TMTag TAG ON TAG.uuid = AREA_TAG.tags
               WHERE AREA_TAG.areas = ?
               ORDER BY TAG."index""#,
            uuid,
        )
    }

    fn titles(&self, sql: &str, uuid: &str) -> Result<Vec<String>> {
        let mut statement = self.connection.prepare_cached(sql)?;
        let titles = statement
            .query_map([uuid], |row| row.get::<_, Option<String>>(0))?
            .flatten_ok()
            .try_collect()?;
        Ok(titles)
    }

    fn checklist_items(&self, todo_uuid: &str) -> Result<Vec<ChecklistItem>> {
        let mut statement = self.connection.prepare_cached(
            r#"SELECT
                   title,
                   status,
                   date(stopDate, 'unixepoch', 'localtime') AS stop_date,
                   uuid,
                   datetime(creationDate, 'unixepoch', 'localtime') AS created,
                   datetime(userModificationDate, 'unixepoch', 'localtime') AS modified
               FROM TMChecklistItem
               WHERE task = ?
               ORDER BY "index""#,
        )?;
        let items = statement
            .query_map([todo_uuid], |row| {
                Ok(ChecklistItem {
                    title: row.get::<_, Option<String>>("title")?.unwrap_or_default(),
                    status: enum_column(row, "status", Status::from_repr)?,
                    stop_date: row.get("stop_date")?,
                    kind: MustBe!("checklist-item"),
                    uuid: row.get("uuid")?,
                    created: row.get("created")?,
                    modified: row.get("modified")?,
                })
            })?
            .try_collect()?;
        Ok(items)
    }

    fn area_rows(&self, uuid: Option<&str>) -> Result<Vec<Area>> {
        let mut statement = self.connection.prepare_cached(
            r#"SELECT
                   AREA.uuid,
                   AREA.title,
                   EXISTS (SELECT 1 FROM TMAreaTag WHERE areas = AREA.uuid) AS has_tags
               FROM TMArea AS AREA
               WHERE ?1 IS NULL OR AREA.uuid = ?1
               ORDER BY AREA."index""#,
        )?;
        let rows: Vec<(Area, bool)> = statement
            .query_map(params![uuid], |row| {
                let area = Area {
                    uuid: row.get("uuid")?,
                    kind: MustBe!("area"),
                    title: row.get::<_, Option<String>>("title")?.unwrap_or_default(),
                    tags: Vec::new(),
                };
                Ok((area, row.get("has_tags")?))
            })?
            .try_collect()?;

        rows.into_iter()
            .map(|(mut area, has_tags)| {
                if has_tags {
                    area.tags = self.tags_of_area(&area.uuid)?;
                }
                Ok(area)
            })
            .try_collect()
    }
}

/// A task as the task query returns it, before related rows are loaded.
struct TaskRow {
    task: Task,
    has_tags: bool,
    has_checklist: bool,
}

impl TaskRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        let kind = enum_column(row, "type", TaskType::from_repr)?.ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Integer,
                "task is neither a to-do, a project nor a heading".into(),
            )
        })?;
        let things_date = |column: &str, decode: fn(i64) -> Option<String>| {
            row.get::<_, Option<i64>>(column)
                .map(|value| value.and_then(decode))
        };

        let task = Task {
            uuid: row.get("uuid")?,
            kind,
            trashed: row.get::<_, Option<bool>>("trashed")?.unwrap_or_default(),
            title: row.get::<_, Option<String>>("title")?.unwrap_or_default(),
            status: enum_column(row, "status", Status::from_repr)?,
            area: row.get("area")?,
            area_title: row.get("area_title")?,
            project: row.get("project")?,
            project_title: row.get("project_title")?,
            heading: row.get("heading")?,
            heading_title: row.get("heading_title")?,
            notes: row.get("notes")?,
            tags: Vec::new(),
            start: enum_column(row, "start", Start::from_repr)?,
            checklist: None,
            start_date: things_date("start_date", decode_things_date)?,
            next_instance_start_date: things_date(
                "next_instance_start_date",
                decode_next_instance_date,
            )?,
            deadline: things_date("deadline", decode_things_date)?,
            reminder_time: things_date("reminder_time", decode_things_time)?,
            stop_date: row.get("stop_date")?,
            created: row.get("created")?,
            modified: row.get("modified")?,
            index: row.get("index")?,
            today_index: row.get("today_index")?,
            items: None,
        };
        Ok(Self {
            task,
            has_tags: row.get("has_tags")?,
            has_checklist: row.get("has_checklist")?,
        })
    }
}

/// Reads an integer column as one of an enum's discriminants. Values Things
/// may add in future read as `None` rather than failing the whole query.
fn enum_column<T>(
    row: &Row<'_>,
    column: &str,
    from_repr: fn(u8) -> Option<T>,
) -> rusqlite::Result<Option<T>> {
    Ok(row
        .get::<_, Option<i64>>(column)?
        .and_then(|value| u8::try_from(value).ok())
        .and_then(from_repr))
}

fn today() -> Date {
    ZonedDateTime::now().date()
}
