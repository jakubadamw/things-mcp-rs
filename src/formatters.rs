//! Renders Things items as human-readable text.

use std::fmt::Write as _;

use itertools::Itertools;
use jiff::{
    ZonedDateTime,
    civil::{Date, DateTime},
};

use crate::things::{
    Area, Checklist, Database, Result, Start, Status, Tag, Task, TaskQuery, TaskType,
};

/// Appends a formatted line to a `String`. Writing to a `String` cannot fail.
macro_rules! line {
    ($text:expr, $($format:tt)*) => {
        write!($text, "\n{}", format_args!($($format)*)).expect("writing to a String")
    };
}

/// Formats a to-do, or any task shown in a list of to-dos.
pub fn format_todo(database: &Database, todo: &Task) -> Result<String> {
    let mut text = format!(
        "Title: {}\nUUID: {}\nType: {}",
        todo.title, todo.uuid, todo.kind
    );

    if let Some(status) = todo.status {
        line!(text, "Status: {status}");
    }

    // A to-do under a heading has no project of its own; its project is the
    // heading's.
    let parent_project = match (&todo.project, &todo.heading) {
        (Some(project), _) => database.task(project)?,
        (None, Some(heading)) => match database.task(heading)?.and_then(|h| h.project) {
            Some(project) => database.task(&project)?,
            None => None,
        },
        (None, None) => None,
    };

    // Things files a to-do under Someday when its project is, without
    // changing the to-do itself.
    if let Some(start) = todo.start {
        let project_is_someday = parent_project
            .as_ref()
            .is_some_and(|project| project.start == Some(Start::Someday));
        if start != Start::Someday && project_is_someday {
            line!(text, "List: {} (inherited from project)", Start::Someday);
        } else {
            line!(text, "List: {start}");
        }
    }

    if let Some(start_date) = non_empty(&todo.start_date) {
        line!(text, "Start Date: {start_date}");
    }
    if let Some(reminder_time) = non_empty(&todo.reminder_time) {
        line!(text, "Reminder: {reminder_time}");
    }
    if let Some(deadline) = non_empty(&todo.deadline) {
        line!(text, "Deadline: {deadline}");
    }
    if let Some(stop_date) = non_empty(&todo.stop_date) {
        line!(text, "Completed: {stop_date}");
    }

    append_timestamps(&mut text, todo);

    if let Some(notes) = non_empty(&todo.notes) {
        line!(text, "Notes: {notes}");
    }
    if let Some(project) = &parent_project {
        line!(text, "Project: {}", project.title);
    }
    if let Some(heading) = non_empty(&todo.heading_title) {
        line!(text, "Heading: {heading}");
    }
    if let Some(area) = non_empty(&todo.area_title) {
        line!(text, "Area: {area}");
    }
    if !todo.tags.is_empty() {
        line!(text, "Tags: {}", todo.tags.iter().join(", "));
    }

    if let Some(Checklist::Items(items)) = &todo.checklist {
        line!(text, "Checklist:");
        for item in items {
            let checkbox = if item.status == Some(Status::Completed) {
                '✓'
            } else {
                '☐'
            };
            line!(text, "  {checkbox} {}", item.title);
        }
    }

    Ok(text)
}

/// Formats a project, optionally listing its to-dos.
pub fn format_project(database: &Database, project: &Task, include_items: bool) -> Result<String> {
    let mut text = format!("Title: {}\nUUID: {}", project.title, project.uuid);

    if let Some(area) = non_empty(&project.area_title) {
        line!(text, "Area: {area}");
    }
    if let Some(notes) = non_empty(&project.notes) {
        line!(text, "Notes: {notes}");
    }
    if !project.tags.is_empty() {
        line!(text, "Tags: {}", project.tags.iter().join(", "));
    }

    append_timestamps(&mut text, project);

    let headings = database.tasks(&TaskQuery {
        project: Some(project.uuid.clone()),
        ..TaskQuery::headings()
    })?;
    append_titles(&mut text, "Headings", headings.iter().map(|h| &h.title));

    if include_items {
        let todos = database.tasks(&TaskQuery {
            project: Some(project.uuid.clone()),
            ..TaskQuery::todos()
        })?;
        append_titles(&mut text, "Tasks", todos.iter().map(|todo| &todo.title));
    }

    Ok(text)
}

/// Formats an area, optionally listing its projects and to-dos.
pub fn format_area(database: &Database, area: &Area, include_items: bool) -> Result<String> {
    let mut text = format!("Title: {}\nUUID: {}", area.title, area.uuid);

    if !area.tags.is_empty() {
        line!(text, "Tags: {}", area.tags.iter().join(", "));
    }

    if include_items {
        let projects = database.tasks(&TaskQuery {
            area: Some(area.uuid.clone()),
            ..TaskQuery::projects()
        })?;
        append_titles(&mut text, "Projects", projects.iter().map(|p| &p.title));

        let todos = database.tasks(&TaskQuery {
            area: Some(area.uuid.clone()),
            ..TaskQuery::todos()
        })?;
        append_titles(&mut text, "Tasks", todos.iter().map(|todo| &todo.title));
    }

    Ok(text)
}

/// Formats a tag, optionally listing the to-dos carrying it.
pub fn format_tag(database: &Database, tag: &Tag, include_items: bool) -> Result<String> {
    let mut text = format!("Title: {}\nUUID: {}", tag.title, tag.uuid);

    if let Some(shortcut) = non_empty(&tag.shortcut) {
        line!(text, "Shortcut: {shortcut}");
    }

    if include_items {
        let todos = database.tasks(&TaskQuery {
            tag: Some(tag.title.clone()),
            ..TaskQuery::todos()
        })?;
        append_titles(
            &mut text,
            "Tagged Items",
            todos.iter().map(|todo| &todo.title),
        );
    }

    Ok(text)
}

/// Formats a heading.
pub fn format_heading(heading: &Task) -> String {
    let mut text = format!(
        "Title: {}\nUUID: {}\nType: {}",
        heading.title,
        heading.uuid,
        TaskType::Heading
    );

    if let Some(project) = non_empty(&heading.project_title) {
        line!(text, "Project: {project}");
    }

    append_timestamps(&mut text, heading);

    if let Some(notes) = non_empty(&heading.notes) {
        line!(text, "Notes: {notes}");
    }

    text
}

/// Appends a titled bullet list, or nothing when there are no titles.
fn append_titles<'a>(text: &mut String, label: &str, titles: impl Iterator<Item = &'a String>) {
    let mut titles = titles.peekable();
    if titles.peek().is_none() {
        return;
    }
    write!(text, "\n\n{label}:").expect("writing to a String");
    for title in titles {
        line!(text, "- {title}");
    }
}

/// Appends the creation and modification times with their ages.
fn append_timestamps(text: &mut String, task: &Task) {
    let now = ZonedDateTime::now().datetime();

    if let Some(created) = non_empty(&task.created) {
        line!(text, "Created: {created}");
        if let Some(age) = calculate_age(created, now) {
            line!(text, "Age: {age}");
        }
    }
    if let Some(modified) = non_empty(&task.modified) {
        line!(text, "Modified: {modified}");
        if let Some(age) = calculate_age(modified, now) {
            line!(text, "Last modified: {age}");
        }
    }
}

/// Describes how long before `now` a local date or date-time was, such as
/// "3 days ago". Returns `None` if `date` cannot be parsed.
pub fn calculate_age(date: &str, now: DateTime) -> Option<String> {
    const SECONDS_PER_DAY: i64 = 86_400;

    let then = parse_local_datetime(date)?;
    let days = now
        .duration_since(then)
        .as_secs()
        .div_euclid(SECONDS_PER_DAY);
    let plural = |count: i64| if count > 1 { "s" } else { "" };

    Some(match days {
        0 => "today".to_owned(),
        1 => "1 day ago".to_owned(),
        _ if days < 7 => format!("{days} days ago"),
        _ if days < 30 => {
            let weeks = days / 7;
            format!("{weeks} week{} ago", plural(weeks))
        }
        _ if days < 365 => {
            let months = days / 30;
            format!("{months} month{} ago", plural(months))
        }
        _ => {
            let years = days / 365;
            format!("{years} year{} ago", plural(years))
        }
    })
}

/// Parses the local times the database layer produces: `YYYY-MM-DD HH:MM:SS`,
/// or a bare `YYYY-MM-DD` taken as midnight.
pub fn parse_local_datetime(value: &str) -> Option<DateTime> {
    value
        .parse::<DateTime>()
        .ok()
        .or_else(|| value.parse::<Date>().ok().map(DateTime::from))
}

fn non_empty(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests;
