//! Exercises the tools as an MCP client would: over the protocol, by name,
//! with JSON arguments.

use std::sync::Arc;

use itertools::Itertools;
use percent_encoding::percent_decode_str;
use pretty_assertions::assert_eq;
use rmcp::{
    RoleClient, ServiceExt,
    model::{CallToolRequestParams, CallToolResult},
    service::RunningService,
};
use serde_json::{Value, json};

use super::ThingsServer;
use crate::{
    test_support::{AUTH_TOKEN, Action, Fixture, RecordingApp, TaskRow, days_ago, days_from_today},
    things::{Start, Status},
};

/// A server over a fixture database, and a client connected to it.
struct Harness {
    fixture: Fixture,
    app: Arc<RecordingApp>,
    client: RunningService<RoleClient, ()>,
}

impl Harness {
    async fn new() -> Self {
        let fixture = Fixture::new();
        let app = RecordingApp::new();
        let client = connect(ThingsServer::with_app(Some(fixture.path()), app.clone())).await;
        Self {
            fixture,
            app,
            client,
        }
    }

    async fn call(&self, tool: &'static str, arguments: Value) -> CallToolResult {
        let Value::Object(arguments) = arguments else {
            panic!("tool arguments must be a JSON object");
        };
        self.client
            .call_tool(CallToolRequestParams::new(tool).with_arguments(arguments))
            .await
            .unwrap_or_else(|error| panic!("{tool} failed at the protocol level: {error}"))
    }

    /// Calls a tool and returns the text of its result.
    async fn text(&self, tool: &'static str, arguments: Value) -> String {
        text_of(&self.call(tool, arguments).await).to_owned()
    }

    /// Calls a read tool and returns the titles of the items it reports.
    async fn titles(&self, tool: &'static str, arguments: Value) -> Vec<String> {
        titles_of(&self.call(tool, arguments).await)
    }
}

async fn connect(server: ThingsServer) -> RunningService<RoleClient, ()> {
    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    tokio::spawn(async move {
        let service = server.serve(server_io).await.expect("server starts");
        service.waiting().await.expect("server runs");
    });
    ().serve(client_io).await.expect("client connects")
}

fn text_of(result: &CallToolResult) -> &str {
    &result
        .content
        .iter()
        .exactly_one()
        .ok()
        .and_then(|content| content.as_text())
        .expect("a single text content block")
        .text
}

fn structured(result: &CallToolResult) -> &Value {
    result
        .structured_content
        .as_ref()
        .expect("structured content")
}

fn titles_of(result: &CallToolResult) -> Vec<String> {
    structured(result)["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["title"].as_str().expect("title").to_owned())
        .collect()
}

/// Inserts to-dos titled `Todo 1` to `Todo {count}` into the Inbox.
fn inbox_todos(fixture: &Fixture, count: usize) {
    for number in 1..=count {
        fixture.task(
            TaskRow::todo(&format!("t{number}"), &format!("Todo {number}")).start(Start::Inbox),
        );
    }
}

// ----------------------------------------------------------------------
// The server as a whole
// ----------------------------------------------------------------------

#[tokio::test]
async fn server_identifies_itself_and_lists_every_tool() {
    let harness = Harness::new().await;

    let info = harness.client.peer_info().expect("server info");
    let implementation = info.server_info.as_ref().expect("implementation");
    assert_eq!(implementation.name, "things-mcp");
    assert_eq!(implementation.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(
        implementation.title.as_deref(),
        Some("Things MCP (unofficial)")
    );
    assert!(
        implementation
            .description
            .as_deref()
            .is_some_and(|text| text.contains("Not affiliated with or endorsed by Cultured Code")),
        "the server disclaims any connection with the makers of Things"
    );
    assert!(info.capabilities.tools.is_some());

    let tools = harness.client.list_all_tools().await.unwrap();
    assert_eq!(
        tools.iter().map(|tool| &*tool.name).sorted().collect_vec(),
        [
            "add_area",
            "add_project",
            "add_todo",
            "bulk_update_todos",
            "get_anytime",
            "get_areas",
            "get_headings",
            "get_inbox",
            "get_logbook",
            "get_projects",
            "get_recent",
            "get_someday",
            "get_tag_usage",
            "get_tagged_items",
            "get_tags",
            "get_today",
            "get_todos",
            "get_trash",
            "get_upcoming",
            "search_advanced",
            "search_items",
            "search_todos",
            "show_item",
            "update_area",
            "update_project",
            "update_todo",
        ]
    );
    assert!(
        tools
            .iter()
            .all(|tool| tool.description.as_deref().is_some_and(|d| !d.is_empty())),
        "every tool is described"
    );
}

#[tokio::test]
async fn tool_schemas_describe_their_arguments() {
    let harness = Harness::new().await;
    let tools = harness.client.list_all_tools().await.unwrap();
    let schema = |name: &str| {
        let tool = tools.iter().find(|tool| tool.name == name).unwrap();
        Value::Object((*tool.input_schema).clone())
    };

    let search = schema("search_advanced");
    assert_eq!(
        search["properties"]
            .as_object()
            .unwrap()
            .keys()
            .sorted()
            .collect_vec(),
        [
            "area",
            "deadline",
            "last",
            "limit",
            "offset",
            "project",
            "start_date",
            "status",
            "stop_date",
            "tag",
            "type"
        ]
    );
    assert_eq!(search.get("required"), None);
    assert_eq!(
        search["properties"]["limit"]["description"],
        "Maximum number of items to return (default: all)"
    );

    assert_eq!(schema("add_todo")["required"], json!(["title"]));
    assert_eq!(schema("get_recent")["required"], json!(["period"]));
    assert_eq!(schema("bulk_update_todos")["required"], json!(["ids"]));
}

#[tokio::test]
async fn an_unavailable_database_is_reported_as_a_tool_error() {
    let client = connect(ThingsServer::with_app(
        Some("/nonexistent/main.sqlite".into()),
        RecordingApp::new(),
    ))
    .await;

    let result = client
        .call_tool(CallToolRequestParams::new("get_inbox"))
        .await
        .unwrap();

    assert_eq!(result.is_error, Some(true));
    assert!(
        text_of(&result).starts_with("Error: cannot open the Things database at /nonexistent/"),
        "{}",
        text_of(&result)
    );
}

// ----------------------------------------------------------------------
// Structured content and pagination
// ----------------------------------------------------------------------

#[tokio::test]
async fn read_tools_return_text_and_structured_content() {
    let harness = Harness::new().await;
    harness
        .fixture
        .task(TaskRow::todo("t1", "Pack").start(Start::Inbox))
        .checklist("t1", &[("Passport", Status::Completed)]);

    let result = harness.call("get_todos", json!({})).await;

    assert_eq!(result.is_error, Some(false));
    assert!(text_of(&result).contains("Checklist:\n  ✓ Passport"));
    let envelope = structured(&result);
    assert_eq!(
        (
            &envelope["count"],
            &envelope["total"],
            &envelope["offset"],
            &envelope["limit"]
        ),
        (&json!(1), &json!(1), &json!(0), &Value::Null)
    );
    let item = &envelope["items"][0];
    assert_eq!(item["uuid"], "t1");
    assert_eq!(item["start"], "Inbox");
    assert_eq!(item["checklist"][0]["title"], "Passport");
    assert_eq!(item["checklist"][0]["type"], "checklist-item");
}

#[tokio::test]
async fn get_todos_can_leave_checklists_out() {
    let harness = Harness::new().await;
    harness
        .fixture
        .task(TaskRow::todo("t1", "Pack"))
        .checklist("t1", &[("Passport", Status::Completed)]);

    let result = harness
        .call("get_todos", json!({"include_items": false}))
        .await;

    assert!(!text_of(&result).contains("Checklist"));
    assert_eq!(structured(&result)["items"][0]["checklist"], true);
}

#[tokio::test]
async fn without_paging_arguments_output_has_no_header() {
    let harness = Harness::new().await;
    inbox_todos(&harness.fixture, 3);

    let text = harness.text("get_inbox", json!({})).await;

    assert!(text.starts_with("Title: Todo 1\n"), "{text}");
    assert_eq!(text.matches("\n\n---\n\n").count(), 2);
    assert!(!text.contains("Showing"));
}

#[tokio::test]
async fn limit_and_offset_shrink_text_and_structured_content_together() {
    let harness = Harness::new().await;
    inbox_todos(&harness.fixture, 5);

    let result = harness
        .call("get_inbox", json!({"limit": 2, "offset": 1}))
        .await;

    assert!(text_of(&result).starts_with("Showing 2-3 of 5 items\n\nTitle: Todo 2\n"));
    assert!(!text_of(&result).contains("Todo 4"));
    assert_eq!(titles_of(&result), ["Todo 2", "Todo 3"]);
    let envelope = structured(&result);
    assert_eq!(
        (
            &envelope["count"],
            &envelope["total"],
            &envelope["offset"],
            &envelope["limit"]
        ),
        (&json!(2), &json!(5), &json!(1), &json!(2))
    );
}

#[tokio::test]
async fn offset_past_the_end_is_distinct_from_an_empty_list() {
    let harness = Harness::new().await;
    assert_eq!(
        harness.text("get_inbox", json!({"offset": 9})).await,
        "No items found"
    );

    inbox_todos(&harness.fixture, 3);
    assert_eq!(
        harness.text("get_inbox", json!({"offset": 9})).await,
        "Showing 0 of 3 items (offset 9 is past the end)"
    );
}

#[tokio::test]
async fn invalid_paging_arguments_are_rejected_before_touching_the_database() {
    // The database does not exist: validation must not get as far as it.
    let client = connect(ThingsServer::with_app(
        Some("/nonexistent/main.sqlite".into()),
        RecordingApp::new(),
    ))
    .await;
    let call = async |tool: &'static str, arguments: Value| {
        let Value::Object(arguments) = arguments else {
            unreachable!()
        };
        client
            .call_tool(CallToolRequestParams::new(tool).with_arguments(arguments))
            .await
            .unwrap()
    };

    for tool in [
        "get_inbox",
        "get_today",
        "get_logbook",
        "get_todos",
        "get_projects",
        "get_headings",
        "search_advanced",
    ] {
        let result = call(tool, json!({"limit": 0})).await;
        assert_eq!(text_of(&result), "Error: limit must be a positive integer");
        assert_eq!(
            structured(&result),
            &json!({"error": "Error: limit must be a positive integer"})
        );

        let result = call(tool, json!({"offset": -1})).await;
        assert_eq!(
            text_of(&result),
            "Error: offset must be zero or a positive integer"
        );
    }

    let result = call("get_recent", json!({"period": "1d", "limit": -5})).await;
    assert_eq!(text_of(&result), "Error: limit must be a positive integer");
}

// ----------------------------------------------------------------------
// Someday projects
// ----------------------------------------------------------------------

/// A Someday project and an active one, each with a to-do directly inside
/// and one under a heading, plus a to-do in no project at all.
fn someday_scenario(fixture: &Fixture, configure: impl Fn(TaskRow) -> TaskRow) {
    fixture
        .task(TaskRow::project("someday", "Someday Project").start(Start::Someday))
        .task(TaskRow::project("active", "Active Project"))
        .task(TaskRow::heading("h-someday", "Later", "someday"))
        .task(TaskRow::heading("h-active", "Now", "active"))
        .task(configure(TaskRow::todo("t1", "In someday project")).in_project("someday"))
        .task(configure(TaskRow::todo("t2", "Under someday heading")).under_heading("h-someday"))
        .task(configure(TaskRow::todo("t3", "In active project")).in_project("active"))
        .task(configure(TaskRow::todo("t4", "Under active heading")).under_heading("h-active"))
        .task(configure(TaskRow::todo("t5", "Loose")));
}

const OUTSIDE_SOMEDAY_PROJECTS: [&str; 3] = ["In active project", "Under active heading", "Loose"];

#[tokio::test]
async fn anytime_hides_todos_of_someday_projects() {
    let harness = Harness::new().await;
    someday_scenario(&harness.fixture, |todo| todo);

    let titles = harness.titles("get_anytime", json!({})).await;

    // Anytime also lists the active project and its heading.
    assert_eq!(
        titles
            .iter()
            .filter(|title| !title.ends_with("Project") && *title != "Now")
            .collect_vec(),
        OUTSIDE_SOMEDAY_PROJECTS
    );
}

#[tokio::test]
async fn today_hides_todos_of_someday_projects() {
    let harness = Harness::new().await;
    someday_scenario(&harness.fixture, |todo| todo.start_date(days_from_today(0)));

    assert_eq!(
        harness.titles("get_today", json!({})).await,
        OUTSIDE_SOMEDAY_PROJECTS
    );
}

#[tokio::test]
async fn upcoming_hides_todos_of_someday_projects() {
    let harness = Harness::new().await;
    someday_scenario(&harness.fixture, |todo| {
        todo.start(Start::Someday).start_date(days_from_today(5))
    });

    assert_eq!(
        harness.titles("get_upcoming", json!({})).await,
        OUTSIDE_SOMEDAY_PROJECTS
    );
}

#[tokio::test]
async fn pagination_applies_after_someday_filtering() {
    let harness = Harness::new().await;
    someday_scenario(&harness.fixture, |todo| todo.start_date(days_from_today(0)));

    let result = harness.call("get_today", json!({"limit": 2})).await;

    assert_eq!(titles_of(&result), OUTSIDE_SOMEDAY_PROJECTS[..2]);
    assert_eq!(structured(&result)["total"], 3);
}

#[tokio::test]
async fn views_are_empty_when_everything_is_in_a_someday_project() {
    let harness = Harness::new().await;
    harness
        .fixture
        .task(TaskRow::project("someday", "Someday Project").start(Start::Someday))
        .task(
            TaskRow::todo("t1", "Hidden")
                .in_project("someday")
                .start_date(days_from_today(0)),
        );

    assert_eq!(harness.text("get_today", json!({})).await, "No items found");
}

#[tokio::test]
async fn someday_includes_todos_of_someday_projects_once() {
    let harness = Harness::new().await;
    someday_scenario(&harness.fixture, |todo| todo);
    harness.fixture.task(
        TaskRow::todo("t6", "Someday in someday project")
            .start(Start::Someday)
            .in_project("someday"),
    );

    let result = harness.call("get_someday", json!({})).await;

    assert_eq!(
        titles_of(&result),
        [
            "Someday Project",
            "Someday in someday project",
            // The headings of a Someday project come along with its to-dos.
            "Later",
            "In someday project",
            "Under someday heading"
        ]
    );
    assert!(text_of(&result).contains("List: Someday (inherited from project)"));
}

// ----------------------------------------------------------------------
// Logbook
// ----------------------------------------------------------------------

#[tokio::test]
async fn logbook_filters_on_completion_not_creation() {
    let harness = Harness::new().await;
    harness
        .fixture
        .task(
            TaskRow::todo("t1", "Old task finished recently")
                .created(days_ago(300.0))
                .completed(days_ago(1.0)),
        )
        .task(TaskRow::todo("t2", "Finished long ago").completed(days_ago(30.0)));

    assert_eq!(
        harness.titles("get_logbook", json!({})).await,
        ["Old task finished recently"]
    );
    assert_eq!(
        harness.titles("get_logbook", json!({"period": "2m"})).await,
        ["Old task finished recently", "Finished long ago"]
    );
}

#[tokio::test]
async fn logbook_merges_completed_and_canceled_newest_first() {
    let harness = Harness::new().await;
    harness
        .fixture
        .task(TaskRow::todo("t1", "Completed first").completed(days_ago(3.0)))
        .task(TaskRow::todo("t2", "Canceled second").canceled(days_ago(2.0)))
        .task(TaskRow::todo("t3", "Completed third").completed(days_ago(1.0)))
        .task(TaskRow::todo("t4", "Canceled too long ago").canceled(days_ago(20.0)))
        .task(TaskRow::todo("t5", "Still open"));

    let result = harness.call("get_logbook", json!({})).await;

    assert_eq!(
        titles_of(&result),
        ["Completed third", "Canceled second", "Completed first"]
    );
    assert_eq!(structured(&result)["items"][1]["status"], "canceled");
    assert!(text_of(&result).contains("Status: canceled"));
}

#[tokio::test]
async fn logbook_limits_to_fifty_entries_unless_told_otherwise() {
    let harness = Harness::new().await;
    for number in 0..60 {
        harness.fixture.task(
            TaskRow::todo(&format!("t{number}"), &format!("Done {number}"))
                .completed(days_ago(1.0 + f64::from(number) / 100.0)),
        );
    }

    let default = harness.call("get_logbook", json!({})).await;
    assert_eq!(structured(&default)["count"], 50);
    assert_eq!(structured(&default)["total"], 60);
    assert_eq!(structured(&default)["limit"], 50);
    assert!(text_of(&default).starts_with("Showing 1-50 of 60 items\n\n"));

    let paged = harness
        .call("get_logbook", json!({"limit": 2, "offset": 1}))
        .await;
    assert_eq!(titles_of(&paged), ["Done 1", "Done 2"]);
}

#[tokio::test]
async fn logbook_can_be_restricted_to_a_project() {
    let harness = Harness::new().await;
    harness
        .fixture
        .task(TaskRow::project("p", "Project"))
        .task(TaskRow::heading("h", "Heading", "p"))
        .task(
            TaskRow::todo("t1", "In project")
                .in_project("p")
                .completed(days_ago(1.0)),
        )
        .task(
            TaskRow::todo("t2", "Under heading")
                .under_heading("h")
                .completed(days_ago(2.0)),
        )
        .task(TaskRow::todo("t3", "Elsewhere").completed(days_ago(1.5)));

    assert_eq!(
        harness
            .titles("get_logbook", json!({"project_uuid": "p"}))
            .await,
        ["In project", "Under heading"]
    );
    assert_eq!(
        harness.titles("get_logbook", json!({})).await,
        ["In project", "Elsewhere", "Under heading"]
    );
}

#[tokio::test]
async fn logbook_rejects_an_invalid_period() {
    let harness = Harness::new().await;

    let result = harness.call("get_logbook", json!({"period": "soon"})).await;

    assert_eq!(
        text_of(&result),
        "Invalid period 'soon'. Use a number followed by d/w/m/y, e.g. '7d', '2w', '3m', '1y'."
    );
    assert_eq!(structured(&result)["error"], text_of(&result));
}

// ----------------------------------------------------------------------
// Other read tools
// ----------------------------------------------------------------------

#[tokio::test]
async fn trash_lists_trashed_todos() {
    let harness = Harness::new().await;
    harness
        .fixture
        .task(TaskRow::todo("t1", "Binned").trashed())
        .task(TaskRow::todo("t2", "Kept"));

    assert_eq!(harness.titles("get_trash", json!({})).await, ["Binned"]);
}

#[tokio::test]
async fn get_todos_filters_by_project_and_rejects_non_projects() {
    let harness = Harness::new().await;
    harness
        .fixture
        .area("a", "Area")
        .task(TaskRow::project("p", "Project"))
        .task(TaskRow::todo("t1", "In project").in_project("p"))
        .task(TaskRow::todo("t2", "Elsewhere"));

    assert_eq!(
        harness
            .titles("get_todos", json!({"project_uuid": "p"}))
            .await,
        ["In project"]
    );
    assert_eq!(
        harness
            .titles("get_todos", json!({"project_uuid": ""}))
            .await,
        ["In project", "Elsewhere"],
        "a blank UUID means no filter"
    );

    for not_a_project in ["missing", "t1", "a"] {
        let result = harness
            .call("get_todos", json!({"project_uuid": not_a_project}))
            .await;
        assert_eq!(
            text_of(&result),
            format!("Error: Invalid project UUID '{not_a_project}'")
        );
        assert_eq!(structured(&result)["error"], text_of(&result));
    }
}

#[tokio::test]
async fn empty_results_have_tool_specific_messages() {
    let harness = Harness::new().await;
    harness.fixture.tag("errand");

    for (tool, arguments, message) in [
        ("get_todos", json!({}), "No todos found"),
        ("get_projects", json!({}), "No projects found"),
        ("get_areas", json!({}), "No areas found"),
        ("get_headings", json!({}), "No headings found"),
        ("search_advanced", json!({}), "No matching todos found"),
        (
            "search_todos",
            json!({"query": "zebra"}),
            "No todos found matching 'zebra'",
        ),
        (
            "get_tagged_items",
            json!({"tag": "errand"}),
            "No items found with tag 'errand'",
        ),
        (
            "get_recent",
            json!({"period": "3d"}),
            "No items found in the last 3d",
        ),
    ] {
        let result = harness.call(tool, arguments).await;
        assert_eq!(text_of(&result), message, "{tool}");
        assert_eq!(structured(&result)["total"], 0, "{tool}");
    }
}

#[tokio::test]
async fn projects_areas_and_tags_list_their_contents_on_request() {
    let harness = Harness::new().await;
    harness
        .fixture
        .tag("errand")
        .area("a", "Household")
        .task(TaskRow::project("p", "Spring clean").in_area("a"))
        .task(TaskRow::heading("h", "Kitchen", "p"))
        .task(TaskRow::todo("t1", "Descale kettle").in_project("p"))
        .task(TaskRow::todo("t2", "Post letter").in_area("a"))
        .tag_task("t2", &["errand"]);

    assert_eq!(
        harness.text("get_projects", json!({})).await,
        "Title: Spring clean\nUUID: p\nArea: Household\n\nHeadings:\n- Kitchen"
    );
    assert_eq!(
        harness
            .text("get_projects", json!({"include_items": true}))
            .await,
        "Title: Spring clean\nUUID: p\nArea: Household\n\nHeadings:\n- Kitchen\
         \n\nTasks:\n- Descale kettle"
    );
    assert_eq!(
        harness.text("get_areas", json!({})).await,
        "Title: Household\nUUID: a"
    );
    assert_eq!(
        harness
            .text("get_areas", json!({"include_items": true}))
            .await,
        "Title: Household\nUUID: a\n\nProjects:\n- Spring clean\n\nTasks:\n- Post letter"
    );
    assert_eq!(
        harness
            .text("get_tags", json!({"include_items": true}))
            .await,
        "Title: errand\nUUID: tag-errand\n\nTagged Items:\n- Post letter"
    );
    assert_eq!(
        harness
            .titles("get_tagged_items", json!({"tag": "errand"}))
            .await,
        ["Post letter"]
    );
}

#[tokio::test]
async fn an_unknown_tag_is_an_error_not_an_empty_result() {
    let harness = Harness::new().await;
    harness.fixture.tag("errand");

    let result = harness
        .call("get_tagged_items", json!({"tag": "errnad"}))
        .await;

    assert_eq!(result.is_error, Some(true));
    assert_eq!(
        text_of(&result),
        "Error: Unrecognized tag: 'errnad'. Valid tags are: errand"
    );
}

#[tokio::test]
async fn tag_usage_sorts_by_total_then_name() {
    let harness = Harness::new().await;
    harness
        .fixture
        .tag("rare")
        .tag("Unused")
        .tag("busy")
        .tag("also-rare")
        .tag("abandoned")
        .task(TaskRow::todo("t1", "One"))
        .task(TaskRow::todo("t2", "Two"))
        .task(TaskRow::todo("t3", "Three").completed(days_ago(1.0)))
        .task(TaskRow::project("p", "Project"))
        .tag_task("t1", &["busy", "rare"])
        .tag_task("t2", &["busy", "also-rare"])
        .tag_task("t3", &["busy"])
        .tag_task("p", &["busy"]);

    // "open" counts open to-dos; "total" counts every tagged item.
    assert_eq!(
        harness.text("get_tag_usage", json!({})).await,
        "busy: 2 open, 4 total\n\
         also-rare: 1 open, 1 total\n\
         rare: 1 open, 1 total\n\
         abandoned: 0 open, 0 total\n\
         Unused: 0 open, 0 total"
    );
    assert_eq!(
        harness
            .text("get_tag_usage", json!({"only_unused": true}))
            .await,
        "abandoned: 0 open, 0 total\nUnused: 0 open, 0 total"
    );
}

#[tokio::test]
async fn tag_usage_handles_absent_and_fully_used_tags() {
    let harness = Harness::new().await;
    assert_eq!(
        harness.text("get_tag_usage", json!({})).await,
        "No tags found"
    );

    harness
        .fixture
        .tag("used")
        .task(TaskRow::todo("t1", "One"))
        .tag_task("t1", &["used"]);
    assert_eq!(
        harness
            .text("get_tag_usage", json!({"only_unused": true}))
            .await,
        "No unused tags"
    );
}

#[tokio::test]
async fn headings_can_be_listed_for_all_projects_or_one() {
    let harness = Harness::new().await;
    harness
        .fixture
        .task(TaskRow::project("p1", "Project 1"))
        .task(TaskRow::project("p2", "Project 2"))
        .task(TaskRow::heading("h1", "Heading 1", "p1"))
        .task(TaskRow::heading("h2", "Heading 2", "p2"));

    assert_eq!(
        harness.text("get_headings", json!({})).await,
        "Title: Heading 1\nUUID: h1\nType: heading\nProject: Project 1\
         \n\n---\n\n\
         Title: Heading 2\nUUID: h2\nType: heading\nProject: Project 2"
    );
    assert_eq!(
        harness
            .titles("get_headings", json!({"project_uuid": "p2"}))
            .await,
        ["Heading 2"]
    );
    assert_eq!(
        harness
            .text("get_headings", json!({"project_uuid": "h1"}))
            .await,
        "Error: Invalid project UUID 'h1'"
    );
}

#[tokio::test]
async fn search_todos_matches_titles_and_notes() {
    let harness = Harness::new().await;
    harness
        .fixture
        .task(TaskRow::todo("t1", "Buy milk"))
        .task(TaskRow::todo("t2", "Shopping").notes("remember the milk"))
        .task(TaskRow::todo("t3", "Pay rent"));

    assert_eq!(
        harness
            .titles("search_todos", json!({"query": "milk"}))
            .await,
        ["Buy milk", "Shopping"]
    );
}

#[tokio::test]
async fn search_advanced_combines_filters() {
    let harness = Harness::new().await;
    harness
        .fixture
        .tag("errand")
        .area("a", "Area")
        .task(TaskRow::project("p", "Project").in_area("a"))
        .task(TaskRow::heading("h", "Heading", "p"))
        .task(
            TaskRow::todo("t1", "Open in project")
                .in_project("p")
                .deadline(days_from_today(3)),
        )
        .task(
            TaskRow::todo("t2", "Done under heading")
                .under_heading("h")
                .completed(days_ago(1.0)),
        )
        .task(TaskRow::todo("t3", "Tagged").in_area("a"))
        .tag_task("t3", &["errand"]);
    let search = async |arguments: Value| harness.titles("search_advanced", arguments).await;

    // To-dos only, and open ones only, unless asked otherwise.
    assert_eq!(search(json!({})).await, ["Open in project", "Tagged"]);
    assert_eq!(search(json!({"type": "project"})).await, ["Project"]);
    assert_eq!(search(json!({"type": "heading"})).await, ["Heading"]);
    assert_eq!(
        search(json!({"status": "completed"})).await,
        ["Done under heading"]
    );
    assert_eq!(
        search(json!({"status": "completed", "project": "p", "stop_date": "past"})).await,
        ["Done under heading"]
    );
    assert_eq!(
        search(json!({"status": "completed", "stop_date": "future"})).await,
        [] as [&str; 0]
    );
    assert_eq!(search(json!({"tag": "errand"})).await, ["Tagged"]);
    assert_eq!(search(json!({"area": "a"})).await, ["Tagged"]);
    assert_eq!(
        search(json!({"area": "a", "type": "project"})).await,
        ["Project"]
    );
    assert_eq!(
        search(json!({"deadline": "future"})).await,
        ["Open in project"]
    );
    assert_eq!(
        search(json!({"deadline": format!("<{}", days_from_today(0))})).await,
        [] as [&str; 0]
    );
    // Blank arguments, as some clients send for "unset", are ignored.
    assert_eq!(
        search(json!({"status": "", "tag": "", "type": null})).await,
        ["Open in project", "Tagged"]
    );
}

#[tokio::test]
async fn search_advanced_explains_invalid_arguments() {
    let harness = Harness::new().await;

    for (arguments, message) in [
        (
            json!({"status": "done"}),
            "Error: Invalid status argument: 'done'. \
             expected one of: incomplete, canceled, completed",
        ),
        (
            json!({"type": "todo"}),
            "Error: Invalid type argument: 'todo'. expected one of: to-do, project, heading",
        ),
        (
            json!({"last": "3m"}),
            "Error: Invalid last argument: '3m'. expected a non-negative integer followed by \
             'd', 'w' or 'y' for days, weeks or years, such as '3d'",
        ),
    ] {
        let result = harness.call("search_advanced", arguments).await;
        assert_eq!(result.is_error, Some(true));
        assert_eq!(text_of(&result), message);
    }

    let result = harness
        .call("search_advanced", json!({"start_date": "2024-02-30"}))
        .await;
    assert_eq!(result.is_error, Some(true));
    assert!(
        text_of(&result).starts_with("Error: Invalid start_date argument: '2024-02-30'. "),
        "{}",
        text_of(&result)
    );
}

#[tokio::test]
async fn recent_uses_a_rolling_window_newest_first() {
    let harness = Harness::new().await;
    harness
        .fixture
        .task(TaskRow::todo("t1", "Created 18h ago").created(days_ago(18.0 / 24.0)))
        .task(TaskRow::todo("t2", "Created 1h ago").created(days_ago(1.0 / 24.0)))
        .task(TaskRow::todo("t3", "Created 30h ago").created(days_ago(30.0 / 24.0)))
        .task(TaskRow::todo("t4", "Created 50d ago").created(days_ago(50.0)))
        .task(
            TaskRow::todo("t5", "Created recently but done")
                .created(days_ago(0.1))
                .completed(days_ago(0.05)),
        );

    // '1d' means the last 24 hours, not "since yesterday midnight".
    assert_eq!(
        harness.titles("get_recent", json!({"period": "1d"})).await,
        ["Created 1h ago", "Created 18h ago"]
    );
    // Months are accepted, counted as 30 days.
    assert_eq!(
        harness.titles("get_recent", json!({"period": "2m"})).await,
        [
            "Created 1h ago",
            "Created 18h ago",
            "Created 30h ago",
            "Created 50d ago"
        ]
    );
    assert_eq!(
        harness
            .titles(
                "get_recent",
                json!({"period": "1w", "limit": 1, "offset": 2})
            )
            .await,
        ["Created 30h ago"]
    );
}

#[tokio::test]
async fn recent_rejects_an_invalid_period() {
    let harness = Harness::new().await;

    assert_eq!(
        harness.text("get_recent", json!({"period": "soon"})).await,
        "Invalid period 'soon'. Use a number followed by d/w/m/y, e.g. '1d', '2w', '3m', '1y'."
    );
}

// ----------------------------------------------------------------------
// Write tools
// ----------------------------------------------------------------------

/// The decoded value of a query parameter of a URL.
fn parameter(url: &str, key: &str) -> Option<String> {
    let (_, query) = url.split_once('?')?;
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(name, _)| *name == key)
        .map(|(_, value)| {
            percent_decode_str(value)
                .decode_utf8()
                .unwrap()
                .into_owned()
        })
}

#[tokio::test]
async fn add_todo_opens_an_add_url() {
    let harness = Harness::new().await;

    let text = harness
        .text(
            "add_todo",
            json!({
                "title": "Buy milk",
                "when": "today",
                "tags": ["errand"],
                "checklist_items": ["Whole", "Oat"],
            }),
        )
        .await;

    assert_eq!(text, "Created new todo: Buy milk");
    assert_eq!(
        harness.app.actions(),
        [Action::OpenUrl(
            "things:///add?title=Buy%20milk&when=today&checklist-items=Whole%0AOat&tags=errand"
                .to_owned()
        )]
    );
}

#[tokio::test]
async fn add_project_opens_an_add_project_url() {
    let harness = Harness::new().await;

    let text = harness
        .text(
            "add_project",
            json!({"title": "Move house", "area_title": "Home", "todos": ["Pack", "Clean"]}),
        )
        .await;

    assert_eq!(text, "Created new project: Move house");
    assert_eq!(
        harness.app.urls(),
        ["things:///add-project?title=Move%20house&area=Home&to-dos=Pack%0AClean"]
    );
}

#[tokio::test]
async fn updates_carry_the_auth_token_from_the_database() {
    let harness = Harness::new().await;

    assert_eq!(
        harness
            .text("update_todo", json!({"id": "t1", "completed": true}))
            .await,
        "Updated todo with ID: t1"
    );
    assert_eq!(
        harness
            .text("update_project", json!({"id": "p1", "title": "Renamed"}))
            .await,
        "Updated project with ID: p1"
    );

    assert_eq!(
        harness.app.urls(),
        [
            format!("things:///update?id=t1&completed=true&auth-token={AUTH_TOKEN}"),
            format!("things:///update-project?id=p1&title=Renamed&auth-token={AUTH_TOKEN}"),
        ]
    );
}

#[tokio::test]
async fn update_todo_can_clear_the_checklist() {
    let harness = Harness::new().await;

    harness
        .call("update_todo", json!({"id": "t1", "checklist_items": []}))
        .await;

    assert_eq!(
        harness.app.urls(),
        [format!(
            "things:///update?id=t1&checklist-items=&auth-token={AUTH_TOKEN}"
        )]
    );
}

#[tokio::test]
async fn show_and_search_open_things() {
    let harness = Harness::new().await;

    assert_eq!(
        harness
            .text("show_item", json!({"id": "today", "filter_tags": ["work"]}))
            .await,
        "Showing item: today"
    );
    assert_eq!(
        harness
            .text("search_items", json!({"query": "tax return"}))
            .await,
        "Searching for 'tax return'"
    );

    assert_eq!(
        harness.app.urls(),
        [
            "things:///show?id=today&filter=work",
            "things:///search?query=tax%20return"
        ]
    );
}

#[tokio::test]
async fn areas_are_created_and_updated_with_applescript() {
    let harness = Harness::new().await;

    assert_eq!(
        harness.text("add_area", json!({"title": "Work"})).await,
        "Created new area: Work (id: new-area-uuid)"
    );
    assert_eq!(
        harness
            .text(
                "update_area",
                json!({"id": "a1", "title": "Office", "tags": ["focus", "deep"]})
            )
            .await,
        "Updated area a1: title='Office', tags=['focus', 'deep']"
    );
    assert_eq!(
        harness
            .text("update_area", json!({"id": "a1", "tags": []}))
            .await,
        "Updated area a1: tags=[]"
    );

    let scripts = harness
        .app
        .actions()
        .into_iter()
        .map(|action| match action {
            Action::RunAppleScript(script) => script,
            Action::OpenUrl(url) => panic!("unexpected URL {url}"),
        })
        .collect_vec();
    assert_eq!(scripts.len(), 3);
    assert!(scripts[0].contains(r#"make new area with properties {name:"Work"}"#));
    assert!(scripts[1].contains(r#"set theArea to area id "a1""#));
    assert!(scripts[1].contains(r#"set name of theArea to "Office""#));
    assert!(scripts[1].contains(r#"set tag names of theArea to "focus,deep""#));
    assert!(scripts[2].contains(r#"set tag names of theArea to """#));
}

#[tokio::test]
async fn update_area_without_changes_does_nothing() {
    let harness = Harness::new().await;

    assert_eq!(
        harness.text("update_area", json!({"id": "a1"})).await,
        "No changes specified — pass title and/or tags."
    );
    assert_eq!(harness.app.actions(), []);
}

#[tokio::test]
async fn bulk_update_sends_every_todo_in_one_url() {
    let harness = Harness::new().await;

    let text = harness
        .text(
            "bulk_update_todos",
            json!({"ids": ["u1", "u2", "u3"], "list_id": "shopping-uuid"}),
        )
        .await;

    assert_eq!(text, "Submitted bulk update for 3 todos");
    let url = harness.app.urls().into_iter().exactly_one().unwrap();
    assert!(url.starts_with("things:///json?data="), "{url}");
    assert_eq!(parameter(&url, "auth-token").as_deref(), Some(AUTH_TOKEN));
    assert_eq!(
        serde_json::from_str::<Value>(&parameter(&url, "data").unwrap()).unwrap(),
        json!([
            {"type": "to-do", "operation": "update", "id": "u1",
             "attributes": {"list-id": "shopping-uuid"}},
            {"type": "to-do", "operation": "update", "id": "u2",
             "attributes": {"list-id": "shopping-uuid"}},
            {"type": "to-do", "operation": "update", "id": "u3",
             "attributes": {"list-id": "shopping-uuid"}},
        ])
    );
}

#[tokio::test]
async fn bulk_update_applies_several_attributes_and_prefers_ids() {
    let harness = Harness::new().await;

    harness
        .call(
            "bulk_update_todos",
            json!({
                "ids": ["u1"],
                "list": "By Title",
                "list_id": "by-uuid",
                "completed": true,
                "add_tags": ["reviewed"],
            }),
        )
        .await;

    let url = harness.app.urls().into_iter().exactly_one().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&parameter(&url, "data").unwrap()).unwrap()[0]["attributes"],
        json!({"list-id": "by-uuid", "add-tags": ["reviewed"], "completed": true})
    );
}

#[tokio::test]
async fn bulk_update_refuses_to_run_without_ids_changes_or_token() {
    let harness = Harness::new().await;

    assert_eq!(
        harness
            .text("bulk_update_todos", json!({"ids": [], "list": "Shopping"}))
            .await,
        "No items to update"
    );
    assert_eq!(
        harness
            .text("bulk_update_todos", json!({"ids": ["u1"]}))
            .await,
        "No changes specified — pass at least one attribute (list, tags, when, …)."
    );

    harness.fixture.without_auth_token();
    assert_eq!(
        harness
            .text(
                "bulk_update_todos",
                json!({"ids": ["u1"], "list": "Shopping"})
            )
            .await,
        "THINGS_AUTH_TOKEN not configured. Bulk updates require it. \
         Enable in Things → Settings → General → Manage."
    );

    assert_eq!(harness.app.actions(), []);
}

#[tokio::test]
async fn missing_required_arguments_are_reported_without_side_effects() {
    let harness = Harness::new().await;

    let result = harness
        .client
        .call_tool(CallToolRequestParams::new("add_todo"))
        .await
        .unwrap();

    assert_eq!(result.is_error, Some(true));
    assert!(
        text_of(&result).contains("missing field `title`"),
        "{}",
        text_of(&result)
    );
    assert_eq!(harness.app.actions(), []);
}
