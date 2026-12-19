//! Builds [Things URL scheme](https://culturedcode.com/things/help/url-scheme/)
//! commands, the only supported way to change data in Things.
//!
//! The request types double as the argument schemas of the MCP tools that
//! issue them, so their field documentation is what MCP clients see.
//!
//! `when` accepts the keywords `today`, `tomorrow`, `evening`, `anytime` and
//! `someday`; a date as `YYYY-MM-DD` or in natural language (`in 3 days`,
//! `next tuesday`); and a date with a reminder time as `YYYY-MM-DD@HH:MM`.

use std::fmt::Display;

use itertools::Itertools;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Everything but RFC 3986 unreserved characters is escaped. In particular
/// `/` must be: Things reads a literal slash in a value as a path delimiter
/// and silently truncates there.
const ESCAPED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

fn escape(value: &str) -> impl Display {
    utf8_percent_encode(value, ESCAPED)
}

/// A `things:///command?key=value&…` URL under construction.
struct Command {
    name: &'static str,
    parameters: Vec<(&'static str, String)>,
}

impl Command {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            parameters: Vec::new(),
        }
    }

    /// Adds a parameter unless its value is `None`. An empty value is kept:
    /// that is how Things is told to clear a field.
    fn with(mut self, key: &'static str, value: Option<impl ToString>) -> Self {
        if let Some(value) = value {
            self.parameters.push((key, value.to_string()));
        }
        self
    }

    /// Adds the token Things requires to modify existing items.
    fn authorized(self, auth_token: Option<&str>) -> Self {
        self.with("auth-token", auth_token.filter(|token| !token.is_empty()))
    }

    fn build(self) -> String {
        let query = self.parameters.iter().format_with("&", |(key, value), f| {
            f(&format_args!("{key}={}", escape(value)))
        });
        if self.parameters.is_empty() {
            format!("things:///{}", self.name)
        } else {
            format!("things:///{}?{query}", self.name)
        }
    }
}

fn comma_separated(values: &Option<Vec<String>>) -> Option<String> {
    values.as_ref().map(|values| values.join(","))
}

/// Joins values one per line, treating an empty list like a missing one.
fn lines(values: &Option<Vec<String>>) -> Option<String> {
    values
        .as_ref()
        .filter(|values| !values.is_empty())
        .map(|values| values.join("\n"))
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
pub struct AddTodo {
    /// Title of the todo
    pub title: String,
    /// Notes for the todo
    pub notes: Option<String>,
    /// When to schedule the todo (today, tomorrow, evening, anytime, someday, or YYYY-MM-DD).
    /// Use YYYY-MM-DD@HH:MM format to add a reminder (e.g., 2024-01-15@14:30)
    pub when: Option<String>,
    /// Deadline for the todo (YYYY-MM-DD)
    pub deadline: Option<String>,
    /// Tags to apply to the todo
    pub tags: Option<Vec<String>>,
    /// Checklist items to add
    pub checklist_items: Option<Vec<String>>,
    /// ID of project/area to add to
    pub list_id: Option<String>,
    /// Title of project/area to add to
    pub list_title: Option<String>,
    /// Heading title to add under
    pub heading: Option<String>,
    /// Heading ID to add under (takes precedence over heading)
    pub heading_id: Option<String>,
}

impl AddTodo {
    pub fn url(&self) -> String {
        Command::new("add")
            .with("title", Some(&self.title))
            .with("notes", self.notes.as_ref())
            .with("when", self.when.as_ref())
            .with("deadline", self.deadline.as_ref())
            .with("checklist-items", lines(&self.checklist_items))
            .with("list-id", self.list_id.as_ref())
            .with("list", self.list_title.as_ref())
            .with("heading", self.heading.as_ref())
            .with("heading-id", self.heading_id.as_ref())
            .with(
                "tags",
                comma_separated(&self.tags).filter(|tags| !tags.is_empty()),
            )
            .build()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
pub struct AddProject {
    /// Title of the project
    pub title: String,
    /// Notes for the project
    pub notes: Option<String>,
    /// When to schedule the project (today, tomorrow, evening, anytime, someday, or YYYY-MM-DD).
    /// Use YYYY-MM-DD@HH:MM format to add a reminder (e.g., 2024-01-15@14:30)
    pub when: Option<String>,
    /// Deadline for the project (YYYY-MM-DD)
    pub deadline: Option<String>,
    /// Tags to apply to the project
    pub tags: Option<Vec<String>>,
    /// ID of area to add to
    pub area_id: Option<String>,
    /// Title of area to add to
    pub area_title: Option<String>,
    /// Initial todos to create in the project
    pub todos: Option<Vec<String>>,
}

impl AddProject {
    pub fn url(&self) -> String {
        Command::new("add-project")
            .with("title", Some(&self.title))
            .with("notes", self.notes.as_ref())
            .with("when", self.when.as_ref())
            .with("deadline", self.deadline.as_ref())
            .with("area-id", self.area_id.as_ref())
            .with("area", self.area_title.as_ref())
            .with("to-dos", lines(&self.todos))
            .with(
                "tags",
                comma_separated(&self.tags).filter(|tags| !tags.is_empty()),
            )
            .build()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
pub struct UpdateTodo {
    /// ID of the todo to update
    pub id: String,
    /// New title
    pub title: Option<String>,
    /// New notes
    pub notes: Option<String>,
    /// New schedule (today, tomorrow, evening, anytime, someday, or YYYY-MM-DD).
    /// Use YYYY-MM-DD@HH:MM format to add a reminder (e.g., 2024-01-15@14:30)
    pub when: Option<String>,
    /// New deadline (YYYY-MM-DD)
    pub deadline: Option<String>,
    /// New tags (replaces all existing tags)
    pub tags: Option<Vec<String>>,
    /// Tags to append without removing existing tags
    pub add_tags: Option<Vec<String>>,
    /// Mark as completed
    pub completed: Option<bool>,
    /// Mark as canceled
    pub canceled: Option<bool>,
    /// The title of a project or area to move the to-do into
    pub list: Option<String>,
    /// The ID of a project or area to move the to-do into (takes precedence over list)
    pub list_id: Option<String>,
    /// The heading title to move the to-do under
    pub heading: Option<String>,
    /// The heading ID to move the to-do under (takes precedence over heading)
    pub heading_id: Option<String>,
    /// Replace the entire checklist with these items. Pass an empty list to clear the checklist.
    pub checklist_items: Option<Vec<String>>,
    /// Add these items to the start of the existing checklist
    pub prepend_checklist_items: Option<Vec<String>>,
    /// Add these items to the end of the existing checklist
    pub append_checklist_items: Option<Vec<String>>,
}

impl UpdateTodo {
    pub fn url(&self, auth_token: Option<&str>) -> String {
        Command::new("update")
            .with("id", Some(&self.id))
            .with("title", self.title.as_ref())
            .with("notes", self.notes.as_ref())
            .with("when", self.when.as_ref())
            .with("deadline", self.deadline.as_ref())
            .with("tags", comma_separated(&self.tags))
            .with("add-tags", comma_separated(&self.add_tags))
            .with("completed", self.completed)
            .with("canceled", self.canceled)
            .with("list", self.list.as_ref())
            .with("list-id", self.list_id.as_ref())
            .with("heading", self.heading.as_ref())
            .with("heading-id", self.heading_id.as_ref())
            // `checklist-items` replaces the whole checklist, so an empty list
            // must reach Things as `checklist-items=`: it is the only way to
            // clear one. Prepending or appending nothing is a no-op, so empty
            // lists are dropped there.
            .with(
                "checklist-items",
                self.checklist_items.as_ref().map(|items| items.join("\n")),
            )
            .with(
                "prepend-checklist-items",
                lines(&self.prepend_checklist_items),
            )
            .with(
                "append-checklist-items",
                lines(&self.append_checklist_items),
            )
            .authorized(auth_token)
            .build()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
pub struct UpdateProject {
    /// ID of the project to update
    pub id: String,
    /// New title
    pub title: Option<String>,
    /// New notes
    pub notes: Option<String>,
    /// New schedule (today, tomorrow, evening, anytime, someday, or YYYY-MM-DD).
    /// Use YYYY-MM-DD@HH:MM format to add a reminder (e.g., 2024-01-15@14:30)
    pub when: Option<String>,
    /// New deadline (YYYY-MM-DD)
    pub deadline: Option<String>,
    /// New tags
    pub tags: Option<Vec<String>>,
    /// Mark as completed
    pub completed: Option<bool>,
    /// Mark as canceled
    pub canceled: Option<bool>,
}

impl UpdateProject {
    pub fn url(&self, auth_token: Option<&str>) -> String {
        Command::new("update-project")
            .with("id", Some(&self.id))
            .with("title", self.title.as_ref())
            .with("notes", self.notes.as_ref())
            .with("when", self.when.as_ref())
            .with("deadline", self.deadline.as_ref())
            .with("tags", comma_separated(&self.tags))
            .with("completed", self.completed)
            .with("canceled", self.canceled)
            .authorized(auth_token)
            .build()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
pub struct BulkUpdateTodos {
    /// UUIDs of todos to update
    pub ids: Vec<String>,
    /// Project/area title to move all into
    pub list: Option<String>,
    /// Project/area UUID to move all into (takes precedence over list)
    pub list_id: Option<String>,
    /// Replace tags on all (existing tags removed)
    pub tags: Option<Vec<String>>,
    /// Append tags to all (existing tags preserved)
    pub add_tags: Option<Vec<String>>,
    /// Reschedule all (today, tomorrow, evening, anytime, someday, or YYYY-MM-DD)
    pub when: Option<String>,
    /// Set deadline on all (YYYY-MM-DD)
    pub deadline: Option<String>,
    /// Move all under this heading title
    pub heading: Option<String>,
    /// Move all under this heading UUID (takes precedence over heading)
    pub heading_id: Option<String>,
    /// Mark all completed
    pub completed: Option<bool>,
    /// Mark all canceled
    pub canceled: Option<bool>,
}

/// The attributes of a to-do in Things' JSON format.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub struct TodoAttributes<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    list_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    list: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tags: Option<&'a [String]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    add_tags: Option<&'a [String]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    when: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    deadline: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    heading_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    heading: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    completed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    canceled: Option<bool>,
}

/// One entry of the payload of Things' `json` command.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TodoUpdate<'a> {
    #[serde(rename = "type")]
    kind: monostate::MustBe!("to-do"),
    operation: monostate::MustBe!("update"),
    id: &'a str,
    attributes: TodoAttributes<'a>,
}

impl BulkUpdateTodos {
    /// The change to apply to every to-do. An ID, being unambiguous, wins
    /// over the title given for the same destination.
    pub fn attributes(&self) -> TodoAttributes<'_> {
        TodoAttributes {
            list_id: self.list_id.as_deref(),
            list: self.list.as_deref().filter(|_| self.list_id.is_none()),
            tags: self.tags.as_deref(),
            add_tags: self.add_tags.as_deref(),
            when: self.when.as_deref(),
            deadline: self.deadline.as_deref(),
            heading_id: self.heading_id.as_deref(),
            heading: self
                .heading
                .as_deref()
                .filter(|_| self.heading_id.is_none()),
            completed: self.completed,
            canceled: self.canceled,
        }
    }

    /// One update per ID, all carrying the same attributes.
    pub fn operations(&self) -> Vec<TodoUpdate<'_>> {
        let attributes = self.attributes();
        self.ids
            .iter()
            .map(|id| TodoUpdate {
                kind: Default::default(),
                operation: Default::default(),
                id,
                attributes: attributes.clone(),
            })
            .collect()
    }
}

impl TodoAttributes<'_> {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Builds a URL for Things' multi-operation `json` command.
///
/// Things demands the token whenever the payload contains an update, so it is
/// included whenever supplied rather than making callers classify the batch.
pub fn json_command(payload: &impl Serialize, auth_token: Option<&str>) -> String {
    let data = serde_json::to_string(payload).expect("payload serialises to JSON");
    Command::new("json")
        .with("data", Some(data))
        .authorized(auth_token)
        .build()
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
pub struct Show {
    /// ID of item to show, or one of: inbox, today, upcoming, anytime, someday, logbook
    pub id: String,
    /// Optional query to filter by
    pub query: Option<String>,
    /// Optional tags to filter by
    pub filter_tags: Option<Vec<String>>,
}

impl Show {
    pub fn url(&self) -> String {
        Command::new("show")
            .with("id", Some(&self.id))
            .with("query", self.query.as_ref())
            .with("filter", comma_separated(&self.filter_tags))
            .build()
    }
}

/// Builds a URL that opens Things' search with `query`.
pub fn search(query: &str) -> String {
    Command::new("search").with("query", Some(query)).build()
}

#[cfg(test)]
mod tests;
