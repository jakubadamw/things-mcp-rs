// Derived from things.py (https://github.com/thingsapi/things.py), version 1.1.0,
// Copyright 2026 Alexander Willner & Michael Belfrage, licensed under the
// Apache License, Version 2.0. A copy of that licence is in LICENSE-APACHE at
// the root of this repository.
//
// This file has been changed from the original: it is a translation of parts
// of things.py from Python to Rust, made in December 2026 for things-mcp.

//! Items stored in the Things database.
//!
//! Field names and serialisation order follow the dictionaries produced by
//! [things.py](https://github.com/thingsapi/things.py), so the JSON emitted in
//! tool results keeps the shape MCP clients already rely on.

use monostate::MustBe;
use serde::{Serialize, Serializer};
use strum::{Display, EnumString, FromRepr, VariantNames};

/// The kind of row in the `TMTask` table. Things calls all three a "task".
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Display, EnumString, FromRepr, VariantNames,
)]
#[repr(u8)]
pub enum TaskType {
    #[serde(rename = "to-do")]
    #[strum(serialize = "to-do")]
    ToDo = 0,
    #[serde(rename = "project")]
    #[strum(serialize = "project")]
    Project = 1,
    #[serde(rename = "heading")]
    #[strum(serialize = "heading")]
    Heading = 2,
}

/// Completion state of a task or checklist item.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Display, EnumString, FromRepr, VariantNames,
)]
#[serde(rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
#[repr(u8)]
pub enum Status {
    Incomplete = 0,
    Canceled = 2,
    Completed = 3,
}

/// The list a task lives in.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Display, EnumString, FromRepr, VariantNames,
)]
#[strum(ascii_case_insensitive)]
#[repr(u8)]
pub enum Start {
    Inbox = 0,
    Anytime = 1,
    Someday = 2,
}

/// A to-do, project or heading.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Task {
    pub uuid: String,
    #[serde(rename = "type")]
    pub kind: TaskType,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub trashed: bool,
    pub title: String,
    pub status: Option<Status>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heading_title: Option<String>,
    pub notes: Option<String>,
    /// Tag titles, in tag order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    pub start: Option<Start>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checklist: Option<Checklist>,
    /// `YYYY-MM-DD`
    pub start_date: Option<String>,
    /// `YYYY-MM-DD`; only set on repeating templates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_instance_start_date: Option<String>,
    /// `YYYY-MM-DD`
    pub deadline: Option<String>,
    /// `HH:MM`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reminder_time: Option<String>,
    /// `YYYY-MM-DD HH:MM:SS`, local time.
    pub stop_date: Option<String>,
    /// `YYYY-MM-DD HH:MM:SS`, local time.
    pub created: Option<String>,
    /// `YYYY-MM-DD HH:MM:SS`, local time.
    pub modified: Option<String>,
    pub index: Option<i64>,
    pub today_index: Option<i64>,
    /// To-dos and headings of a project, or to-dos of a heading. Only
    /// populated when a query asks for nested items.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<Task>>,
}

/// The checklist of a to-do.
#[derive(Debug, Clone, PartialEq)]
pub enum Checklist {
    /// The to-do has a checklist, but the query did not ask for its items.
    NotLoaded,
    Items(Vec<ChecklistItem>),
}

impl Serialize for Checklist {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::NotLoaded => serializer.serialize_bool(true),
            Self::Items(items) => items.serialize(serializer),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChecklistItem {
    pub title: String,
    pub status: Option<Status>,
    /// `YYYY-MM-DD`, local time.
    pub stop_date: Option<String>,
    #[serde(rename = "type")]
    pub kind: MustBe!("checklist-item"),
    pub uuid: String,
    /// `YYYY-MM-DD HH:MM:SS`, local time.
    pub created: Option<String>,
    /// `YYYY-MM-DD HH:MM:SS`, local time.
    pub modified: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Area {
    pub uuid: String,
    #[serde(rename = "type")]
    pub kind: MustBe!("area"),
    pub title: String,
    /// Tag titles, in tag order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Tag {
    pub uuid: String,
    #[serde(rename = "type")]
    pub kind: MustBe!("tag"),
    pub title: String,
    pub shortcut: Option<String>,
}

/// Anything that can be looked up by UUID.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Task(Box<Task>),
    Area(Area),
    Tag(Tag),
}

impl Item {
    pub fn title(&self) -> &str {
        match self {
            Self::Task(task) => &task.title,
            Self::Area(area) => &area.title,
            Self::Tag(tag) => &tag.title,
        }
    }

    /// The item as a project, if it is one.
    pub fn into_project(self) -> Option<Task> {
        match self {
            Self::Task(task) if task.kind == TaskType::Project => Some(*task),
            _ => None,
        }
    }
}
