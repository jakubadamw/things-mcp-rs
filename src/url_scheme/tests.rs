use percent_encoding::percent_decode_str;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use super::*;

fn strings(values: &[&str]) -> Option<Vec<String>> {
    Some(values.iter().map(|&value| value.to_owned()).collect())
}

fn text(value: &str) -> Option<String> {
    Some(value.to_owned())
}

/// The decoded value of a query parameter, if the URL has it.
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

// ----------------------------------------------------------------------
// Encoding
// ----------------------------------------------------------------------

#[test]
fn command_without_parameters_has_no_query() {
    assert_eq!(Command::new("add").build(), "things:///add");
}

#[test]
fn parameters_are_percent_encoded_in_order() {
    let url = Command::new("add")
        .with("title", Some("Test Task"))
        .with("notes", Some("Test notes"))
        .build();

    assert_eq!(url, "things:///add?title=Test%20Task&notes=Test%20notes");
}

#[test]
fn missing_values_are_skipped_but_empty_ones_kept() {
    let url = Command::new("update")
        .with("title", Some("Test"))
        .with("notes", None::<&str>)
        .with("when", Some(""))
        .build();

    assert_eq!(url, "things:///update?title=Test&when=");
}

#[test]
fn booleans_are_lowercase() {
    let url = Command::new("update")
        .with("completed", Some(true))
        .with("canceled", Some(false))
        .build();

    assert_eq!(url, "things:///update?completed=true&canceled=false");
}

#[test]
fn slashes_in_values_are_encoded() {
    // Things reads a literal slash as a path delimiter and truncates there.
    let url = UpdateProject {
        id: "p".to_owned(),
        title: text("Example 2/13 project title"),
        ..UpdateProject::default()
    }
    .url(None);

    assert!(
        url.contains("title=Example%202%2F13%20project%20title"),
        "{url}"
    );
    assert!(!url.contains("2/13"));
}

#[test]
fn reserved_and_non_ascii_characters_are_encoded() {
    let url = search("test & query + special = ? # ü");

    assert_eq!(
        url,
        "things:///search?query=test%20%26%20query%20%2B%20special%20%3D%20%3F%20%23%20%C3%BC"
    );
}

#[test]
fn unreserved_characters_are_left_alone() {
    assert_eq!(search("AZaz09-._~"), "things:///search?query=AZaz09-._~");
}

// ----------------------------------------------------------------------
// add
// ----------------------------------------------------------------------

#[test]
fn add_todo_minimal() {
    let todo = AddTodo {
        title: "Test Todo".to_owned(),
        ..AddTodo::default()
    };

    assert_eq!(todo.url(), "things:///add?title=Test%20Todo");
}

#[test]
fn add_todo_full() {
    let todo = AddTodo {
        title: "Test Todo".to_owned(),
        notes: text("Test notes"),
        when: text("today"),
        deadline: text("2024-01-20"),
        tags: strings(&["work", "urgent"]),
        checklist_items: strings(&["Item 1", "Item 2"]),
        list_id: text("inbox-id"),
        list_title: text("Inbox"),
        heading: text("Important"),
        heading_id: text("heading-uuid"),
    };

    assert_eq!(
        todo.url(),
        "things:///add?title=Test%20Todo&notes=Test%20notes&when=today&deadline=2024-01-20\
         &checklist-items=Item%201%0AItem%202&list-id=inbox-id&list=Inbox&heading=Important\
         &heading-id=heading-uuid&tags=work%2Curgent"
    );
}

#[test]
fn add_todo_drops_empty_lists() {
    let todo = AddTodo {
        title: "Test".to_owned(),
        tags: strings(&[]),
        checklist_items: strings(&[]),
        ..AddTodo::default()
    };

    assert_eq!(todo.url(), "things:///add?title=Test");
}

#[test]
fn add_todo_with_reminder_encodes_at_sign_and_colon() {
    let todo = AddTodo {
        title: "Test task".to_owned(),
        when: text("2024-06-15@10:00"),
        ..AddTodo::default()
    };

    assert!(todo.url().contains("when=2024-06-15%4010%3A00"));
}

#[test]
fn add_project_minimal() {
    let project = AddProject {
        title: "Test Project".to_owned(),
        ..AddProject::default()
    };

    assert_eq!(project.url(), "things:///add-project?title=Test%20Project");
}

#[test]
fn add_project_full() {
    let project = AddProject {
        title: "Test Project".to_owned(),
        notes: text("Project notes"),
        when: text("someday"),
        deadline: text("2024-12-31"),
        tags: strings(&["important", "work"]),
        area_id: text("area-123"),
        area_title: text("Work Area"),
        todos: strings(&["Task 1", "Task 2", "Task 3"]),
    };

    assert_eq!(
        project.url(),
        "things:///add-project?title=Test%20Project&notes=Project%20notes&when=someday\
         &deadline=2024-12-31&area-id=area-123&area=Work%20Area\
         &to-dos=Task%201%0ATask%202%0ATask%203&tags=important%2Cwork"
    );
}

// ----------------------------------------------------------------------
// update
// ----------------------------------------------------------------------

#[test]
fn update_todo_minimal_carries_id_and_token() {
    let todo = UpdateTodo {
        id: "todo-123".to_owned(),
        ..UpdateTodo::default()
    };

    assert_eq!(
        todo.url(Some("auth-token")),
        "things:///update?id=todo-123&auth-token=auth-token"
    );
}

#[test]
fn update_todo_without_token_omits_it() {
    let todo = UpdateTodo {
        id: "todo-123".to_owned(),
        ..UpdateTodo::default()
    };

    assert_eq!(todo.url(None), "things:///update?id=todo-123");
    assert_eq!(todo.url(Some("")), "things:///update?id=todo-123");
}

#[test]
fn update_todo_full() {
    let todo = UpdateTodo {
        id: "todo-123".to_owned(),
        title: text("Updated Title"),
        notes: text("Updated notes"),
        when: text("tomorrow"),
        deadline: text("2024-02-01"),
        tags: strings(&["updated", "tag"]),
        add_tags: strings(&["extra"]),
        completed: Some(true),
        canceled: Some(false),
        list: text("Inbox"),
        list_id: text("inbox-id"),
        heading: text("New Heading"),
        heading_id: text("heading-uuid"),
        checklist_items: strings(&["Step 1", "Step 2"]),
        prepend_checklist_items: strings(&["New first"]),
        append_checklist_items: strings(&["Extra A", "Extra B"]),
    };

    assert_eq!(
        todo.url(Some("auth-token")),
        "things:///update?id=todo-123&title=Updated%20Title&notes=Updated%20notes&when=tomorrow\
         &deadline=2024-02-01&tags=updated%2Ctag&add-tags=extra&completed=true&canceled=false\
         &list=Inbox&list-id=inbox-id&heading=New%20Heading&heading-id=heading-uuid\
         &checklist-items=Step%201%0AStep%202&prepend-checklist-items=New%20first\
         &append-checklist-items=Extra%20A%0AExtra%20B&auth-token=auth-token"
    );
}

#[test]
fn update_todo_empty_checklist_clears_it() {
    // `checklist-items` replaces the checklist, so sending it empty is the
    // only way to remove every item.
    let todo = UpdateTodo {
        id: "todo-123".to_owned(),
        checklist_items: strings(&[]),
        ..UpdateTodo::default()
    };

    assert_eq!(
        todo.url(None),
        "things:///update?id=todo-123&checklist-items="
    );
}

#[test]
fn update_todo_omitted_checklist_is_untouched() {
    let todo = UpdateTodo {
        id: "todo-123".to_owned(),
        title: text("Renamed"),
        ..UpdateTodo::default()
    };

    assert!(!todo.url(None).contains("checklist-items"));
}

#[test]
fn update_todo_empty_prepend_and_append_are_dropped() {
    let todo = UpdateTodo {
        id: "todo-123".to_owned(),
        prepend_checklist_items: strings(&[]),
        append_checklist_items: strings(&[]),
        ..UpdateTodo::default()
    };

    assert_eq!(todo.url(None), "things:///update?id=todo-123");
}

#[test]
fn update_todo_empty_values_clear_fields() {
    let todo = UpdateTodo {
        id: "todo-123".to_owned(),
        notes: text(""),
        tags: strings(&[]),
        ..UpdateTodo::default()
    };

    assert_eq!(todo.url(None), "things:///update?id=todo-123&notes=&tags=");
}

#[test]
fn update_todo_add_tags_does_not_replace_tags() {
    let todo = UpdateTodo {
        id: "todo-123".to_owned(),
        add_tags: strings(&["new1", "new2"]),
        ..UpdateTodo::default()
    };

    assert_eq!(
        todo.url(None),
        "things:///update?id=todo-123&add-tags=new1%2Cnew2"
    );
}

#[test]
fn update_project_minimal_carries_id_and_token() {
    let project = UpdateProject {
        id: "project-123".to_owned(),
        ..UpdateProject::default()
    };

    assert_eq!(
        project.url(Some("auth-token")),
        "things:///update-project?id=project-123&auth-token=auth-token"
    );
}

#[test]
fn update_project_full() {
    let project = UpdateProject {
        id: "project-123".to_owned(),
        title: text("Updated Project"),
        notes: text("Updated description"),
        when: text("anytime"),
        deadline: text("2024-06-30"),
        tags: strings(&["updated"]),
        completed: Some(false),
        canceled: Some(true),
    };

    assert_eq!(
        project.url(Some("t")),
        "things:///update-project?id=project-123&title=Updated%20Project\
         &notes=Updated%20description&when=anytime&deadline=2024-06-30&tags=updated\
         &completed=false&canceled=true&auth-token=t"
    );
}

// ----------------------------------------------------------------------
// show and search
// ----------------------------------------------------------------------

#[test]
fn show_minimal() {
    let show = Show {
        id: "item-123".to_owned(),
        ..Show::default()
    };

    assert_eq!(show.url(), "things:///show?id=item-123");
}

#[test]
fn show_with_query_and_filter_tags() {
    let show = Show {
        id: "list-123".to_owned(),
        query: text("important"),
        filter_tags: strings(&["work", "urgent"]),
    };

    assert_eq!(
        show.url(),
        "things:///show?id=list-123&query=important&filter=work%2Curgent"
    );
}

#[test]
fn search_simple() {
    assert_eq!(search("test query"), "things:///search?query=test%20query");
}

// ----------------------------------------------------------------------
// json
// ----------------------------------------------------------------------

fn payload(url: &str) -> Value {
    serde_json::from_str(&parameter(url, "data").expect("data parameter")).unwrap()
}

#[test]
fn json_command_includes_auth_token() {
    let url = json_command(
        &json!([{"type": "to-do", "attributes": {"title": "x"}}]),
        Some("abc"),
    );

    assert!(url.starts_with("things:///json?data="), "{url}");
    assert_eq!(parameter(&url, "auth-token").as_deref(), Some("abc"));
}

#[test]
fn json_command_skips_token_when_absent() {
    let url = json_command(
        &json!([{"type": "to-do", "attributes": {"title": "x"}}]),
        None,
    );

    assert!(!url.contains("auth-token="));
}

#[test]
fn bulk_update_serialises_one_operation_per_id() {
    let update = BulkUpdateTodos {
        ids: vec!["u1".to_owned(), "u2".to_owned()],
        list_id: text("shopping-uuid"),
        ..BulkUpdateTodos::default()
    };

    let url = json_command(&update.operations(), Some("t"));

    assert_eq!(
        payload(&url),
        json!([
            {"type": "to-do", "operation": "update", "id": "u1",
             "attributes": {"list-id": "shopping-uuid"}},
            {"type": "to-do", "operation": "update", "id": "u2",
             "attributes": {"list-id": "shopping-uuid"}},
        ])
    );
}

#[test]
fn bulk_update_uses_hyphenated_attribute_names() {
    let update = BulkUpdateTodos {
        ids: vec!["u1".to_owned()],
        list: text("Shopping"),
        tags: strings(&["a"]),
        add_tags: strings(&["b", "c"]),
        when: text("today"),
        deadline: text("2024-01-20"),
        heading: text("Dairy"),
        completed: Some(true),
        canceled: Some(false),
        ..BulkUpdateTodos::default()
    };

    assert_eq!(
        serde_json::to_value(update.attributes()).unwrap(),
        json!({
            "list": "Shopping",
            "tags": ["a"],
            "add-tags": ["b", "c"],
            "when": "today",
            "deadline": "2024-01-20",
            "heading": "Dairy",
            "completed": true,
            "canceled": false,
        })
    );
}

#[test]
fn bulk_update_ids_take_precedence_over_titles() {
    let update = BulkUpdateTodos {
        ids: vec!["u1".to_owned()],
        list: text("By title"),
        list_id: text("by-id"),
        heading: text("By title"),
        heading_id: text("heading-id"),
        ..BulkUpdateTodos::default()
    };

    assert_eq!(
        serde_json::to_value(update.attributes()).unwrap(),
        json!({"list-id": "by-id", "heading-id": "heading-id"})
    );
}

#[test]
fn bulk_update_without_changes_has_empty_attributes() {
    let update = BulkUpdateTodos {
        ids: vec!["u1".to_owned()],
        ..BulkUpdateTodos::default()
    };

    assert!(update.attributes().is_empty());
    assert!(
        !BulkUpdateTodos {
            completed: Some(false),
            ..update
        }
        .attributes()
        .is_empty()
    );
}
