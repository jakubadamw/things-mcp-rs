use itertools::Itertools;
use jiff::civil::date;
use pretty_assertions::assert_eq;
use serde_json::json;

use super::*;
use crate::test_support::{AUTH_TOKEN, Fixture, TaskRow, days_ago, days_from_today};

fn titles(tasks: &[Task]) -> Vec<&str> {
    tasks.iter().map(|task| task.title.as_str()).collect()
}

fn all(database: &Database) -> Vec<Task> {
    database.tasks(&TaskQuery::default()).unwrap()
}

// ----------------------------------------------------------------------
// Opening
// ----------------------------------------------------------------------

#[test]
fn open_reports_a_missing_database() {
    let error = Database::open("/nonexistent/main.sqlite").err().unwrap();

    assert!(matches!(error, Error::Open { .. }), "{error}");
    assert!(error.to_string().contains("/nonexistent/main.sqlite"));
}

#[test]
fn open_rejects_databases_older_than_things_3_17_4() {
    let fixture = Fixture::new();
    fixture.execute(
        "UPDATE Meta SET value = '<plist version=\"1.0\"><integer>21</integer></plist>'
         WHERE key = 'databaseVersion'",
    );

    let error = Database::open(fixture.path()).err().unwrap();

    assert!(matches!(error, Error::UnsupportedVersion(21)), "{error}");
}

#[test]
fn open_reads_the_schema_version() {
    assert_eq!(Fixture::new().database().version().unwrap(), 26);
}

#[test]
fn the_database_cannot_be_written_through_the_connection() {
    let fixture = Fixture::new();
    fixture.task(TaskRow::todo("t1", "Keep me"));
    let database = fixture.database();

    // A hostile search term is data, not SQL.
    let found = database
        .tasks(&TaskQuery {
            search: Some("'; DELETE FROM TMTask; --".to_owned()),
            ..TaskQuery::default()
        })
        .unwrap();

    assert!(found.is_empty());
    assert_eq!(titles(&all(&database)), ["Keep me"]);
}

// ----------------------------------------------------------------------
// Which tasks a query returns
// ----------------------------------------------------------------------

#[test]
fn default_query_returns_only_open_untrashed_tasks_in_index_order() {
    let fixture = Fixture::new();
    fixture
        .task(TaskRow::todo("t2", "Second").index(2))
        .task(TaskRow::todo("t1", "First").index(1))
        .task(TaskRow::todo("done", "Done").completed(days_ago(1.0)))
        .task(TaskRow::todo("dropped", "Dropped").canceled(days_ago(1.0)))
        .task(TaskRow::todo("binned", "Binned").trashed())
        .task(TaskRow::todo("template", "Template").repeating(date(2030, 1, 1)));

    assert_eq!(titles(&all(&fixture.database())), ["First", "Second"]);
}

#[test]
fn tasks_in_a_trashed_project_or_under_its_headings_are_hidden() {
    let fixture = Fixture::new();
    fixture
        .task(TaskRow::project("p", "Binned project").trashed())
        .task(TaskRow::heading("h", "Heading", "p"))
        .task(TaskRow::todo("t1", "Directly in project").in_project("p"))
        .task(TaskRow::todo("t2", "Under heading").under_heading("h"))
        .task(TaskRow::todo("t3", "Elsewhere"));
    let database = fixture.database();

    assert_eq!(titles(&all(&database)), ["Elsewhere"]);

    let regardless = database
        .tasks(&TaskQuery {
            context_trashed: None,
            ..TaskQuery::todos()
        })
        .unwrap();
    assert_eq!(
        titles(&regardless),
        ["Directly in project", "Under heading", "Elsewhere"]
    );
}

#[test]
fn project_filter_includes_todos_under_the_projects_headings() {
    let fixture = Fixture::new();
    fixture
        .task(TaskRow::project("p", "Project"))
        .task(TaskRow::heading("h", "Heading", "p"))
        .task(TaskRow::todo("t1", "Direct").in_project("p"))
        .task(TaskRow::todo("t2", "Via heading").under_heading("h"))
        .task(TaskRow::todo("t3", "Unrelated"));

    let todos = fixture
        .database()
        .tasks(&TaskQuery {
            project: Some("p".to_owned()),
            ..TaskQuery::todos()
        })
        .unwrap();

    assert_eq!(titles(&todos), ["Direct", "Via heading"]);
}

#[test]
fn filters_by_type_status_start_area_and_heading() {
    let fixture = Fixture::new();
    fixture
        .area("a", "Area")
        .task(TaskRow::project("p", "Project").in_area("a"))
        .task(TaskRow::heading("h", "Heading", "p"))
        .task(TaskRow::todo("t1", "Inbox todo").start(Start::Inbox))
        .task(TaskRow::todo("t2", "Area todo").in_area("a"))
        .task(TaskRow::todo("t3", "Heading todo").under_heading("h"))
        .task(TaskRow::todo("t4", "Finished").completed(days_ago(1.0)));
    let database = fixture.database();
    let query = |query: TaskQuery| database.tasks(&query).unwrap();

    assert_eq!(titles(&query(TaskQuery::projects())), ["Project"]);
    assert_eq!(titles(&query(TaskQuery::headings())), ["Heading"]);
    assert_eq!(
        titles(&query(TaskQuery {
            status: Some(Status::Completed),
            ..TaskQuery::default()
        })),
        ["Finished"]
    );
    assert_eq!(
        titles(&query(TaskQuery {
            start: Some(Start::Inbox),
            ..TaskQuery::default()
        })),
        ["Inbox todo"]
    );
    assert_eq!(
        titles(&query(TaskQuery {
            area: Some("a".to_owned()),
            ..TaskQuery::default()
        })),
        ["Project", "Area todo"]
    );
    assert_eq!(
        titles(&query(TaskQuery {
            heading: Some("h".to_owned()),
            ..TaskQuery::default()
        })),
        ["Heading todo"]
    );
}

#[test]
fn search_matches_title_notes_and_area_title() {
    let fixture = Fixture::new();
    fixture
        .area("a", "Garden")
        .task(TaskRow::todo("t1", "Water the garden"))
        .task(TaskRow::todo("t2", "Buy seeds").notes("for the GARDEN beds"))
        .task(TaskRow::todo("t3", "Mow").in_area("a"))
        .task(TaskRow::todo("t4", "Pay rent"));
    let database = fixture.database();
    let search = |term: &str| {
        database
            .tasks(&TaskQuery {
                search: Some(term.to_owned()),
                ..TaskQuery::default()
            })
            .unwrap()
    };

    assert_eq!(
        titles(&search("garden")),
        ["Water the garden", "Buy seeds", "Mow"]
    );
    // The term is a LIKE pattern, so its wildcards work.
    assert_eq!(titles(&search("Water%garden")), ["Water the garden"]);
    assert_eq!(titles(&search("nothing like this")), [] as [&str; 0]);
}

#[test]
fn tag_filter_matches_tagged_tasks_and_rejects_unknown_tags() {
    let fixture = Fixture::new();
    fixture
        .tag("errand")
        .tag("home")
        .task(TaskRow::todo("t1", "Post letter"))
        .task(TaskRow::todo("t2", "Hoover"))
        .tag_task("t1", &["errand"])
        .tag_task("t2", &["home", "errand"]);
    let database = fixture.database();
    let tagged = |tag: &str| {
        database.tasks(&TaskQuery {
            tag: Some(tag.to_owned()),
            ..TaskQuery::default()
        })
    };

    assert_eq!(
        titles(&tagged("errand").unwrap()),
        ["Post letter", "Hoover"]
    );
    assert_eq!(titles(&tagged("home").unwrap()), ["Hoover"]);

    let error = tagged("errnad").unwrap_err();
    assert_eq!(
        error.to_string(),
        "Unrecognized tag: 'errnad'. Valid tags are: errand, home"
    );
}

#[test]
fn date_filters_compare_start_dates_deadlines_and_stop_dates() {
    let fixture = Fixture::new();
    fixture
        .task(TaskRow::todo("t1", "Early").start_date(date(2024, 1, 10)))
        .task(
            TaskRow::todo("t2", "Late")
                .start_date(date(2024, 2, 20))
                .deadline(date(2024, 3, 1)),
        )
        .task(TaskRow::todo("t3", "Unscheduled"))
        .task(TaskRow::todo("t4", "Finished").completed(days_ago(400.0)));
    let database = fixture.database();
    let query = |query: TaskQuery| database.tasks(&query).unwrap();
    let filter = |text: &str| Some(text.parse::<DateFilter>().unwrap());

    assert_eq!(
        titles(&query(TaskQuery {
            start_date: filter("2024-01-10"),
            ..TaskQuery::default()
        })),
        ["Early"]
    );
    assert_eq!(
        titles(&query(TaskQuery {
            start_date: filter(">2024-01-10"),
            ..TaskQuery::default()
        })),
        ["Late"]
    );
    assert_eq!(
        titles(&query(TaskQuery {
            start_date: Some(DateFilter::IsSet(false)),
            ..TaskQuery::default()
        })),
        ["Unscheduled"]
    );
    assert_eq!(
        titles(&query(TaskQuery {
            deadline: filter("<=2024-03-01"),
            ..TaskQuery::default()
        })),
        ["Late"]
    );
    assert_eq!(
        titles(&query(TaskQuery {
            status: Some(Status::Completed),
            stop_date: filter("past"),
            ..TaskQuery::default()
        })),
        ["Finished"]
    );
    assert_eq!(
        titles(&query(TaskQuery {
            status: Some(Status::Completed),
            stop_date: filter(&format!(">={}", days_from_today(-30))),
            ..TaskQuery::default()
        })),
        [] as [&str; 0]
    );
}

#[test]
fn last_returns_tasks_created_within_the_period_newest_first() {
    let fixture = Fixture::new();
    fixture
        .task(TaskRow::todo("t1", "Older").created(days_ago(2.0)))
        .task(TaskRow::todo("t2", "Newer").created(days_ago(0.5)))
        .task(TaskRow::todo("t3", "Ancient").created(days_ago(40.0)));
    let database = fixture.database();

    assert_eq!(
        titles(&database.last(Period::days(3)).unwrap()),
        ["Newer", "Older"]
    );
    assert_eq!(
        titles(&database.last("1y".parse().unwrap()).unwrap()),
        ["Newer", "Older", "Ancient"]
    );
}

#[test]
fn count_agrees_with_the_number_of_tasks() {
    let fixture = Fixture::new();
    fixture
        .tag("errand")
        .tag("home")
        .task(TaskRow::todo("t1", "One"))
        .task(TaskRow::todo("t2", "Two"))
        .task(TaskRow::todo("t3", "Three").completed(days_ago(1.0)))
        // Carrying two tags must not count a task twice.
        .tag_task("t1", &["errand", "home"]);
    let database = fixture.database();

    assert_eq!(database.count_tasks(&TaskQuery::default()).unwrap(), 2);
    assert_eq!(
        database
            .count_tasks(&TaskQuery {
                status: None,
                ..TaskQuery::default()
            })
            .unwrap(),
        3
    );
}

// ----------------------------------------------------------------------
// What a task carries
// ----------------------------------------------------------------------

#[test]
fn a_task_carries_its_context_dates_and_tags() {
    let fixture = Fixture::new();
    fixture
        .area("a", "Household")
        .tag("zeta")
        .tag("alpha")
        .task(TaskRow::project("p", "Spring clean").in_area("a"))
        .task(TaskRow::heading("h", "Kitchen", "p"))
        .task(
            TaskRow::todo("t", "Descale kettle")
                .notes("Use citric acid")
                .under_heading("h")
                .start_date(date(2024, 1, 15))
                .deadline(date(2024, 1, 20))
                .reminder(14, 30)
                .today_index(7),
        )
        // Tag order is that of the tags themselves, not of their application.
        .tag_task("t", &["alpha", "zeta"]);

    let task = fixture.database().task("t").unwrap().unwrap();

    assert_eq!(task.kind, TaskType::ToDo);
    assert_eq!(task.status, Some(Status::Incomplete));
    assert_eq!(task.start, Some(Start::Anytime));
    assert_eq!(task.notes.as_deref(), Some("Use citric acid"));
    assert_eq!(task.heading.as_deref(), Some("h"));
    assert_eq!(task.heading_title.as_deref(), Some("Kitchen"));
    assert_eq!(task.project, None, "its project is the heading's");
    assert_eq!(task.start_date.as_deref(), Some("2024-01-15"));
    assert_eq!(task.deadline.as_deref(), Some("2024-01-20"));
    assert_eq!(task.reminder_time.as_deref(), Some("14:30"));
    assert_eq!(task.today_index, Some(7));
    assert_eq!(task.tags, ["zeta", "alpha"]);
}

#[test]
fn timestamps_are_rendered_in_local_time() {
    let fixture = Fixture::new();
    let created = days_ago(3.0);
    fixture.task(
        TaskRow::todo("t", "Task")
            .created(created)
            .modified(created),
    );

    let task = fixture.database().task("t").unwrap().unwrap();

    let expected = jiff::Timestamp::from_second(created as i64)
        .unwrap()
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .strftime("%Y-%m-%d %H:%M:%S")
        .to_string();
    assert_eq!(task.created.as_deref(), Some(expected.as_str()));
    assert_eq!(task.modified.as_deref(), Some(expected.as_str()));
    assert_eq!(task.stop_date, None);
}

#[test]
fn checklists_are_flagged_and_loaded_only_on_request() {
    let fixture = Fixture::new();
    fixture.task(TaskRow::todo("t", "Pack")).checklist(
        "t",
        &[
            ("Passport", Status::Completed),
            ("Charger", Status::Incomplete),
        ],
    );
    let database = fixture.database();

    let flagged = &database.tasks(&TaskQuery::default()).unwrap()[0];
    assert_eq!(flagged.checklist, Some(Checklist::NotLoaded));

    let loaded = &database
        .tasks(&TaskQuery {
            include_items: true,
            ..TaskQuery::default()
        })
        .unwrap()[0];
    let Some(Checklist::Items(items)) = &loaded.checklist else {
        panic!("checklist not loaded: {:?}", loaded.checklist);
    };
    assert_eq!(
        items
            .iter()
            .map(|item| (item.title.as_str(), item.status))
            .collect_vec(),
        [
            ("Passport", Some(Status::Completed)),
            ("Charger", Some(Status::Incomplete))
        ]
    );
    assert!(
        items[0].created < items[0].modified,
        "created is not modified"
    );
}

#[test]
fn projects_and_headings_nest_their_tasks_on_request() {
    let fixture = Fixture::new();
    fixture
        .task(TaskRow::project("p", "Project"))
        .task(TaskRow::heading("h", "Heading", "p"))
        .task(TaskRow::todo("t1", "Under heading").under_heading("h"))
        .task(TaskRow::todo("t2", "Loose").in_project("p"));

    let projects = fixture
        .database()
        .tasks(&TaskQuery {
            include_items: true,
            ..TaskQuery::projects()
        })
        .unwrap();

    let items = projects[0].items.as_deref().unwrap();
    // To-dos come before headings, as in the app.
    assert_eq!(titles(items), ["Under heading", "Loose", "Heading"]);
    let heading = items.last().unwrap();
    assert_eq!(titles(heading.items.as_deref().unwrap()), ["Under heading"]);
}

#[test]
fn tasks_serialise_like_things_py_dictionaries() {
    let fixture = Fixture::new();
    fixture
        .tag("errand")
        .task(
            TaskRow::todo("t", "Post letter")
                .start(Start::Inbox)
                .index(3),
        )
        .tag_task("t", &["errand"])
        .checklist("t", &[("Stamp", Status::Incomplete)]);

    let task = &fixture.database().tasks(&TaskQuery::default()).unwrap()[0];

    // Absent context, reminders and trash state are omitted; other unset
    // fields are null.
    assert_eq!(
        serde_json::to_value(task).unwrap(),
        json!({
            "uuid": "t",
            "type": "to-do",
            "title": "Post letter",
            "status": "incomplete",
            "notes": "",
            "tags": ["errand"],
            "start": "Inbox",
            "checklist": true,
            "start_date": null,
            "deadline": null,
            "stop_date": null,
            "created": null,
            "modified": null,
            "index": 3,
            "today_index": 0,
        })
    );
    assert_eq!(
        serde_json::to_string(task)
            .unwrap()
            .split_once(",\"title\"")
            .unwrap()
            .0,
        r#"{"uuid":"t","type":"to-do""#,
        "keys keep the order things.py uses"
    );
}

// ----------------------------------------------------------------------
// The lists of the Things sidebar
// ----------------------------------------------------------------------

#[test]
fn inbox_anytime_and_someday_follow_the_start_column() {
    let fixture = Fixture::new();
    fixture
        .task(TaskRow::todo("t1", "In inbox").start(Start::Inbox))
        .task(TaskRow::todo("t2", "Any time"))
        .task(TaskRow::todo("t3", "Some day").start(Start::Someday))
        .task(
            TaskRow::todo("t4", "Scheduled")
                .start(Start::Someday)
                .start_date(days_from_today(10)),
        );
    let database = fixture.database();

    assert_eq!(titles(&database.inbox().unwrap()), ["In inbox"]);
    assert_eq!(titles(&database.anytime().unwrap()), ["Any time"]);
    // A Someday task with a start date belongs to Upcoming instead.
    assert_eq!(titles(&database.someday().unwrap()), ["Some day"]);
}

#[test]
fn today_predicts_what_things_would_show_now() {
    let fixture = Fixture::new();
    fixture
        .task(
            TaskRow::todo("t1", "Already in Today")
                .start_date(days_from_today(-1))
                .today_index(5),
        )
        .task(
            TaskRow::todo("t2", "Scheduled for today")
                .start(Start::Someday)
                .start_date(days_from_today(0))
                .today_index(1),
        )
        .task(TaskRow::todo("t3", "Overdue").deadline(days_from_today(-2)))
        .task(
            TaskRow::todo("t4", "Overdue but dismissed")
                .deadline(days_from_today(-2))
                .deadline_suppressed(),
        )
        .task(
            TaskRow::todo("t5", "Scheduled for later")
                .start(Start::Someday)
                .start_date(days_from_today(3)),
        )
        .task(TaskRow::todo("t6", "Plain anytime"));

    let today = fixture.database().today().unwrap();

    // Ordered by position in Today, then start date; no start date sorts first.
    assert_eq!(
        titles(&today),
        ["Overdue", "Scheduled for today", "Already in Today"]
    );
}

#[test]
fn upcoming_lists_scheduled_and_repeating_tasks_soonest_first() {
    let fixture = Fixture::new();
    fixture
        .task(
            TaskRow::todo("t1", "In a fortnight")
                .start(Start::Someday)
                .start_date(days_from_today(14)),
        )
        .task(
            TaskRow::todo("t2", "Repeats next week")
                .start(Start::Someday)
                .repeating(days_from_today(7)),
        )
        .task(
            TaskRow::todo("t3", "Tomorrow")
                .start(Start::Someday)
                .start_date(days_from_today(1)),
        )
        .task(
            TaskRow::todo("t4", "Started already")
                .start(Start::Someday)
                .start_date(days_from_today(0)),
        );

    let upcoming = fixture.database().upcoming().unwrap();

    assert_eq!(
        titles(&upcoming),
        ["Tomorrow", "Repeats next week", "In a fortnight"]
    );
    assert_eq!(upcoming[1].start_date, None);
    assert_eq!(
        upcoming[1].next_instance_start_date,
        Some(days_from_today(7).to_string())
    );
}

#[test]
fn trash_holds_trashed_tasks_of_any_status() {
    let fixture = Fixture::new();
    fixture
        .task(TaskRow::todo("t1", "Binned open").trashed())
        .task(
            TaskRow::todo("t2", "Binned done")
                .trashed()
                .completed(days_ago(1.0)),
        )
        .task(TaskRow::todo("t3", "Kept"));

    let trash = fixture.database().trash().unwrap();

    assert_eq!(titles(&trash), ["Binned open", "Binned done"]);
    assert!(trash.iter().all(|task| task.trashed));
    assert_eq!(
        serde_json::to_value(&trash[0]).unwrap()["trashed"],
        json!(true)
    );
}

// ----------------------------------------------------------------------
// Areas, tags, lookups and settings
// ----------------------------------------------------------------------

#[test]
fn areas_carry_their_tags() {
    let fixture = Fixture::new();
    fixture
        .tag("focus")
        .area("a1", "Work")
        .area("a2", "Home")
        .tag_area("a1", &["focus"]);
    let database = fixture.database();

    let areas = database.areas().unwrap();

    assert_eq!(
        serde_json::to_value(&areas).unwrap(),
        json!([
            {"uuid": "a1", "type": "area", "title": "Work", "tags": ["focus"]},
            {"uuid": "a2", "type": "area", "title": "Home"},
        ])
    );
    assert_eq!(database.area("a2").unwrap(), Some(areas[1].clone()));
    assert_eq!(database.area("missing").unwrap(), None);
}

#[test]
fn tags_are_listed_in_order_with_shortcuts() {
    let fixture = Fixture::new();
    fixture.tag_with_shortcut("work", Some("w")).tag("home");

    assert_eq!(
        serde_json::to_value(fixture.database().tags().unwrap()).unwrap(),
        json!([
            {"uuid": "tag-work", "type": "tag", "title": "work", "shortcut": "w"},
            {"uuid": "tag-home", "type": "tag", "title": "home", "shortcut": null},
        ])
    );
}

#[test]
fn get_finds_tasks_areas_and_tags_by_uuid() {
    let fixture = Fixture::new();
    fixture
        .area("a", "Area")
        .tag("tag")
        .task(TaskRow::project("p", "Project"))
        // Lookups by UUID see through status and trash state.
        .task(
            TaskRow::todo("t", "Finished and binned")
                .trashed()
                .completed(days_ago(1.0)),
        );
    let database = fixture.database();
    let title = |uuid: &str| {
        database
            .get(uuid)
            .unwrap()
            .map(|item| item.title().to_owned())
    };

    assert_eq!(title("t").as_deref(), Some("Finished and binned"));
    assert_eq!(title("a").as_deref(), Some("Area"));
    assert_eq!(title("tag-tag").as_deref(), Some("tag"));
    assert_eq!(title("missing"), None);

    assert!(database.get("p").unwrap().unwrap().into_project().is_some());
    assert!(database.get("t").unwrap().unwrap().into_project().is_none());
    assert!(database.get("a").unwrap().unwrap().into_project().is_none());
}

#[test]
fn auth_token_is_read_when_things_urls_are_enabled() {
    let fixture = Fixture::new();
    assert_eq!(
        fixture.database().auth_token().unwrap().as_deref(),
        Some(AUTH_TOKEN)
    );

    fixture.without_auth_token();
    assert_eq!(fixture.database().auth_token().unwrap(), None);
}

#[test]
fn arguments_are_parsed_with_helpful_errors() {
    assert_eq!(
        parse_variant::<Status>("status", "completed").unwrap(),
        Status::Completed
    );
    assert_eq!(
        parse_variant::<Start>("start", "someday").unwrap(),
        Start::Someday
    );
    assert_eq!(
        parse_variant::<TaskType>("type", "todo")
            .unwrap_err()
            .to_string(),
        "Invalid type argument: 'todo'. expected one of: to-do, project, heading"
    );
    assert!(
        parse_argument::<DateFilter>("deadline", "soon")
            .unwrap_err()
            .to_string()
            .starts_with("Invalid deadline argument: 'soon'. expected 'future', 'past' or a date")
    );
    assert!(parse_argument::<Period>("last", "3m").is_err());
}
