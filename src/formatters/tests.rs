use jiff::civil::{DateTime, datetime};
use pretty_assertions::assert_eq;
use rstest::rstest;

use super::*;
use crate::{
    test_support::{Fixture, TaskRow, bare_task, days_ago},
    things::{ChecklistItem, TaskType},
};

const NOW: DateTime = datetime(2024, 6, 15, 12, 0, 0, 0);

fn todo(title: &str) -> Task {
    bare_task(TaskType::ToDo, "todo-uuid", title)
}

fn text(value: &str) -> Option<String> {
    Some(value.to_owned())
}

fn checklist_item(title: &str, status: Status) -> ChecklistItem {
    ChecklistItem {
        title: title.to_owned(),
        status: Some(status),
        stop_date: None,
        kind: Default::default(),
        uuid: format!("item-{title}"),
        created: None,
        modified: None,
    }
}

/// Formats a to-do that needs nothing looked up.
fn format(todo: &Task) -> String {
    format_todo(&Fixture::new().database(), todo).unwrap()
}

// ----------------------------------------------------------------------
// Ages
// ----------------------------------------------------------------------

#[rstest]
#[case("2024-06-15 08:00:00", "today")]
#[case("2024-06-14 12:00:00", "1 day ago")]
#[case("2024-06-14 13:00:00", "today")]
#[case("2024-06-12 09:30:00", "3 days ago")]
#[case("2024-06-08 12:00:00", "1 week ago")]
#[case("2024-05-25 12:00:00", "3 weeks ago")]
#[case("2024-05-16 12:00:00", "1 month ago")]
#[case("2024-03-15 12:00:00", "3 months ago")]
#[case("2023-06-17 12:00:00", "12 months ago")]
#[case("2023-06-15 12:00:00", "1 year ago")]
#[case("2021-06-15 12:00:00", "3 years ago")]
#[case("2024-06-12", "3 days ago")]
#[case("2024-06-12T09:30:00", "3 days ago")]
fn age_is_described_in_the_largest_whole_unit(#[case] then: &str, #[case] expected: &str) {
    assert_eq!(calculate_age(then, NOW).as_deref(), Some(expected));
}

#[rstest]
#[case("")]
#[case("invalid-date")]
#[case("None")]
#[case("2024-13-45 10:00:00")]
fn age_of_an_unparseable_date_is_unknown(#[case] then: &str) {
    assert_eq!(calculate_age(then, NOW), None);
}

// ----------------------------------------------------------------------
// To-dos
// ----------------------------------------------------------------------

#[test]
fn todo_minimal() {
    assert_eq!(
        format(&todo("Test Todo")),
        "Title: Test Todo\nUUID: todo-uuid\nType: to-do"
    );
}

#[test]
fn todo_with_status_and_list() {
    let todo = Task {
        status: Some(Status::Completed),
        start: Some(Start::Inbox),
        ..todo("Test Todo")
    };

    assert_eq!(
        format(&todo),
        "Title: Test Todo\nUUID: todo-uuid\nType: to-do\nStatus: completed\nList: Inbox"
    );
}

#[test]
fn todo_with_dates() {
    let todo = Task {
        start_date: text("2024-01-15"),
        reminder_time: text("14:30"),
        deadline: text("2024-01-20"),
        stop_date: text("2024-01-18 09:00:00"),
        ..todo("Test Todo")
    };

    assert!(format(&todo).ends_with(
        "\nStart Date: 2024-01-15\nReminder: 14:30\nDeadline: 2024-01-20\
         \nCompleted: 2024-01-18 09:00:00"
    ));
}

#[test]
fn todo_without_reminder_has_no_reminder_line() {
    let todo = Task {
        start_date: text("2024-01-15"),
        ..todo("Test Todo")
    };

    assert!(!format(&todo).contains("Reminder:"));
}

#[test]
fn todo_with_created_and_modified_shows_ages() {
    let todo = Task {
        created: text("2020-01-15 10:30:00"),
        modified: text("2020-03-01 08:00:00"),
        ..todo("Test Todo")
    };

    let text = format(&todo);

    assert!(
        text.contains("\nCreated: 2020-01-15 10:30:00\nAge: "),
        "{text}"
    );
    assert!(
        text.contains("\nModified: 2020-03-01 08:00:00\nLast modified: "),
        "{text}"
    );
    assert!(text.contains("years ago"), "{text}");
}

#[test]
fn todo_with_unparseable_timestamps_shows_them_without_ages() {
    let todo = Task {
        created: text("invalid-date"),
        modified: text("also-invalid"),
        ..todo("Test Todo")
    };

    assert_eq!(
        format(&todo),
        "Title: Test Todo\nUUID: todo-uuid\nType: to-do\nCreated: invalid-date\
         \nModified: also-invalid"
    );
}

#[test]
fn todo_with_notes_and_tags() {
    let todo = Task {
        notes: text("These are test notes"),
        tags: vec![
            "work".to_owned(),
            "urgent".to_owned(),
            "important".to_owned(),
        ],
        ..todo("Test Todo")
    };

    assert!(
        format(&todo).ends_with("\nNotes: These are test notes\nTags: work, urgent, important")
    );
}

#[test]
fn todo_with_empty_fields_omits_them() {
    let todo = Task {
        notes: text(""),
        start_date: text(""),
        ..todo("Test Todo")
    };

    assert_eq!(
        format(&todo),
        "Title: Test Todo\nUUID: todo-uuid\nType: to-do"
    );
}

#[test]
fn todo_with_checklist() {
    let todo = Task {
        checklist: Some(Checklist::Items(vec![
            checklist_item("First item", Status::Completed),
            checklist_item("Second item", Status::Incomplete),
            checklist_item("Third item", Status::Canceled),
        ])),
        ..todo("Test Todo")
    };

    assert!(
        format(&todo).ends_with("\nChecklist:\n  ✓ First item\n  ☐ Second item\n  ☐ Third item")
    );
}

#[test]
fn todo_with_unloaded_checklist_does_not_mention_it() {
    let todo = Task {
        checklist: Some(Checklist::NotLoaded),
        ..todo("Test Todo")
    };

    assert!(!format(&todo).contains("Checklist"));
}

#[test]
fn todo_shows_its_project_heading_and_area() {
    let fixture = Fixture::new();
    fixture
        .area("a", "Mock Area")
        .task(TaskRow::project("p", "Mock Project").in_area("a"))
        .task(TaskRow::heading("h", "Mock Heading", "p"))
        .task(
            TaskRow::todo("t1", "In project")
                .in_project("p")
                .in_area("a"),
        )
        .task(TaskRow::todo("t2", "Under heading").under_heading("h"));
    let database = fixture.database();
    let format = |uuid| format_todo(&database, &database.task(uuid).unwrap().unwrap()).unwrap();

    assert!(format("t1").ends_with("\nProject: Mock Project\nArea: Mock Area"));
    // A to-do under a heading is shown with the heading's project.
    assert!(format("t2").ends_with("\nProject: Mock Project\nHeading: Mock Heading"));
}

#[test]
fn todo_with_missing_project_omits_it() {
    let todo = Task {
        project: text("nonexistent-project"),
        ..todo("Test Todo")
    };

    assert!(!format(&todo).contains("Project:"));
}

#[test]
fn todo_inherits_someday_from_its_project() {
    let fixture = Fixture::new();
    fixture
        .task(TaskRow::project("someday", "Someday Project").start(Start::Someday))
        .task(TaskRow::project("active", "Active Project"))
        .task(TaskRow::heading("h-someday", "Heading", "someday"))
        .task(TaskRow::heading("h-active", "Heading", "active"))
        .task(TaskRow::todo("t1", "Direct").in_project("someday"))
        .task(TaskRow::todo("t2", "Via heading").under_heading("h-someday"))
        .task(TaskRow::todo("t3", "Active").in_project("active"))
        .task(TaskRow::todo("t4", "Active via heading").under_heading("h-active"))
        .task(
            TaskRow::todo("t5", "Already someday")
                .start(Start::Someday)
                .in_project("someday"),
        );
    let database = fixture.database();
    let list_line = |uuid| {
        format_todo(&database, &database.task(uuid).unwrap().unwrap())
            .unwrap()
            .lines()
            .find(|line| line.starts_with("List:"))
            .unwrap()
            .to_owned()
    };

    assert_eq!(list_line("t1"), "List: Someday (inherited from project)");
    assert_eq!(list_line("t2"), "List: Someday (inherited from project)");
    assert_eq!(list_line("t3"), "List: Anytime");
    assert_eq!(list_line("t4"), "List: Anytime");
    assert_eq!(list_line("t5"), "List: Someday");
}

#[test]
fn todo_complete() {
    let fixture = Fixture::new();
    fixture
        .area("a", "Mock Area")
        .tag("work")
        .tag("urgent")
        .task(TaskRow::project("p", "Mock Project"))
        .task(
            TaskRow::todo("t", "Test Todo")
                .notes("Test notes")
                .start(Start::Inbox)
                .start_date(jiff::civil::date(2024, 1, 15))
                .deadline(jiff::civil::date(2024, 1, 20))
                .in_project("p")
                .in_area("a"),
        )
        .tag_task("t", &["work", "urgent"])
        .checklist(
            "t",
            &[
                ("First item", Status::Completed),
                ("Second item", Status::Incomplete),
            ],
        );
    let database = fixture.database();
    let todo = database
        .tasks(&TaskQuery {
            include_items: true,
            ..TaskQuery::todos()
        })
        .unwrap()
        .remove(0);

    assert_eq!(
        format_todo(&database, &todo).unwrap(),
        "Title: Test Todo\n\
         UUID: t\n\
         Type: to-do\n\
         Status: incomplete\n\
         List: Inbox\n\
         Start Date: 2024-01-15\n\
         Deadline: 2024-01-20\n\
         Notes: Test notes\n\
         Project: Mock Project\n\
         Area: Mock Area\n\
         Tags: work, urgent\n\
         Checklist:\n  ✓ First item\n  ☐ Second item"
    );
}

// ----------------------------------------------------------------------
// Projects
// ----------------------------------------------------------------------

#[test]
fn project_minimal() {
    let fixture = Fixture::new();
    fixture.task(TaskRow::project("p", "Test Project"));
    let database = fixture.database();
    let project = database.task("p").unwrap().unwrap();

    assert_eq!(
        format_project(&database, &project, false).unwrap(),
        "Title: Test Project\nUUID: p"
    );
    assert_eq!(
        format_project(&database, &project, true).unwrap(),
        "Title: Test Project\nUUID: p",
        "an empty project lists no tasks"
    );
}

#[test]
fn project_with_details_headings_and_tasks() {
    let fixture = Fixture::new();
    fixture
        .area("a", "Mock Area")
        .tag("important")
        .task(
            TaskRow::project("p", "Test Project")
                .notes("Project description")
                .in_area("a")
                .created(days_ago(3.0)),
        )
        .tag_task("p", &["important"])
        .task(TaskRow::heading("h1", "Planning", "p"))
        .task(TaskRow::heading("h2", "Execution", "p"))
        .task(TaskRow::todo("t1", "Task 1").in_project("p"))
        .task(TaskRow::todo("t2", "Task 2").under_heading("h1"))
        .task(
            TaskRow::todo("t3", "Finished")
                .in_project("p")
                .completed(days_ago(1.0)),
        );
    let database = fixture.database();
    let project = database.task("p").unwrap().unwrap();
    let created = project.created.clone().unwrap();

    assert_eq!(
        format_project(&database, &project, false).unwrap(),
        format!(
            "Title: Test Project\nUUID: p\nArea: Mock Area\nNotes: Project description\
             \nTags: important\nCreated: {created}\nAge: 3 days ago\
             \n\nHeadings:\n- Planning\n- Execution"
        )
    );
    assert!(
        format_project(&database, &project, true)
            .unwrap()
            .ends_with("\n\nHeadings:\n- Planning\n- Execution\n\nTasks:\n- Task 1\n- Task 2")
    );
}

// ----------------------------------------------------------------------
// Areas
// ----------------------------------------------------------------------

#[test]
fn area_minimal_and_with_tags() {
    let fixture = Fixture::new();
    fixture
        .tag("personal")
        .tag("health")
        .area("a1", "Plain")
        .area("a2", "Tagged")
        .tag_area("a2", &["personal", "health"]);
    let database = fixture.database();
    let areas = database.areas().unwrap();

    assert_eq!(
        format_area(&database, &areas[0], true).unwrap(),
        "Title: Plain\nUUID: a1"
    );
    assert_eq!(
        format_area(&database, &areas[1], false).unwrap(),
        "Title: Tagged\nUUID: a2\nTags: personal, health"
    );
}

#[test]
fn area_with_items_lists_projects_and_tasks() {
    let fixture = Fixture::new();
    fixture
        .area("a", "Test Area")
        .task(TaskRow::project("p1", "Project 1").in_area("a"))
        .task(TaskRow::project("p2", "Project 2").in_area("a"))
        .task(TaskRow::todo("t1", "Task 1").in_area("a"))
        .task(TaskRow::todo("t2", "Elsewhere"));
    let database = fixture.database();
    let area = database.area("a").unwrap().unwrap();

    assert_eq!(
        format_area(&database, &area, true).unwrap(),
        "Title: Test Area\nUUID: a\n\nProjects:\n- Project 1\n- Project 2\n\nTasks:\n- Task 1"
    );
    assert_eq!(
        format_area(&database, &area, false).unwrap(),
        "Title: Test Area\nUUID: a"
    );
}

// ----------------------------------------------------------------------
// Tags
// ----------------------------------------------------------------------

#[test]
fn tag_with_shortcut_and_items() {
    let fixture = Fixture::new();
    fixture
        .tag("plain")
        .tag_with_shortcut("work", Some("cmd+w"))
        .task(TaskRow::todo("t1", "Task 1"))
        .task(TaskRow::todo("t2", "Task 2"))
        .task(TaskRow::project("p", "A tagged project"))
        .tag_task("t1", &["work"])
        .tag_task("t2", &["work"])
        .tag_task("p", &["work"]);
    let database = fixture.database();
    let tags = database.tags().unwrap();

    assert_eq!(
        format_tag(&database, &tags[0], true).unwrap(),
        "Title: plain\nUUID: tag-plain"
    );
    assert_eq!(
        format_tag(&database, &tags[1], false).unwrap(),
        "Title: work\nUUID: tag-work\nShortcut: cmd+w"
    );
    assert_eq!(
        format_tag(&database, &tags[1], true).unwrap(),
        "Title: work\nUUID: tag-work\nShortcut: cmd+w\n\nTagged Items:\n- Task 1\n- Task 2"
    );
}

// ----------------------------------------------------------------------
// Headings
// ----------------------------------------------------------------------

#[test]
fn heading_minimal() {
    let heading = bare_task(TaskType::Heading, "heading-uuid", "Test Heading");

    assert_eq!(
        format_heading(&heading),
        "Title: Test Heading\nUUID: heading-uuid\nType: heading"
    );
}

#[test]
fn heading_with_project_timestamps_and_notes() {
    let heading = Task {
        project: text("project-uuid"),
        project_title: text("Test Project"),
        created: text("invalid-date"),
        notes: text("Heading notes"),
        ..bare_task(TaskType::Heading, "heading-uuid", "Test Heading")
    };

    assert_eq!(
        format_heading(&heading),
        "Title: Test Heading\nUUID: heading-uuid\nType: heading\nProject: Test Project\
         \nCreated: invalid-date\nNotes: Heading notes"
    );
}

#[test]
fn heading_read_from_the_database_names_its_project() {
    let fixture = Fixture::new();
    fixture
        .task(TaskRow::project("p", "Looked-up Project"))
        .task(TaskRow::heading("h", "Test Heading", "p"));
    let heading = fixture.database().task("h").unwrap().unwrap();

    assert!(format_heading(&heading).contains("\nProject: Looked-up Project"));
}
