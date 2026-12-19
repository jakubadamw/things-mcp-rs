//! Tools that change data in Things, through its URL scheme or AppleScript.

use itertools::Itertools;
use rmcp::{handler::server::wrapper::Parameters, tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;

use super::{ThingsServer, ToolResult, text};
use crate::{
    app::{add_area_script, update_area_script},
    url_scheme::{
        self, AddProject, AddTodo, BulkUpdateTodos, Show, UpdateProject, UpdateTodo, json_command,
    },
};

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct AddArea {
    /// Title of the area
    pub title: String,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct UpdateArea {
    /// UUID of the area to update
    pub id: String,
    /// New name for the area
    pub title: Option<String>,
    /// Tags to set on the area (replaces existing tags; only tags that already exist in Things are applied)
    pub tags: Option<Vec<String>>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct SearchItems {
    /// Search query
    pub query: String,
}

#[tool_router(router = write_router, vis = "pub(super)")]
impl ThingsServer {
    /// Create a new todo in Things
    #[tool]
    async fn add_todo(&self, Parameters(todo): Parameters<AddTodo>) -> ToolResult {
        self.run(move |backend| {
            backend.app.open_url(&todo.url())?;
            Ok(text(format!("Created new todo: {}", todo.title)))
        })
        .await
    }

    /// Create a new Area in Things 3.
    ///
    /// Areas are top-level containers in Things 3 (e.g. "Work", "Personal", "Backlog").
    /// The Things URL scheme cannot create Areas, so this uses AppleScript.
    #[tool]
    async fn add_area(&self, Parameters(AddArea { title }): Parameters<AddArea>) -> ToolResult {
        self.run(move |backend| {
            let id = backend.app.run_applescript(&add_area_script(&title))?;
            Ok(text(format!("Created new area: {title} (id: {id})")))
        })
        .await
    }

    /// Update an existing Area in Things 3 (rename and/or set tags).
    ///
    /// The Things URL scheme has no area operations, so this uses AppleScript.
    /// Only the fields you provide are changed.
    ///
    /// Note: there is no delete_area tool by design — deleting an Area in Things
    /// also deletes every project it contains, which is destructive and cannot be
    /// undone. Areas can be created, read, and updated here, but not deleted.
    #[tool]
    async fn update_area(&self, Parameters(area): Parameters<UpdateArea>) -> ToolResult {
        let UpdateArea { id, title, tags } = area;
        let Some(script) = update_area_script(&id, title.as_deref(), tags.as_deref()) else {
            return Ok(text("No changes specified — pass title and/or tags."));
        };

        self.run(move |backend| {
            backend.app.run_applescript(&script)?;
            let changes = [
                title.map(|title| format!("title='{title}'")),
                tags.map(|tags| {
                    format!(
                        "tags=[{}]",
                        tags.iter().map(|tag| format!("'{tag}'")).join(", ")
                    )
                }),
            ];
            Ok(text(format!(
                "Updated area {id}: {}",
                changes.iter().flatten().join(", ")
            )))
        })
        .await
    }

    /// Create a new project in Things
    #[tool]
    async fn add_project(&self, Parameters(project): Parameters<AddProject>) -> ToolResult {
        self.run(move |backend| {
            backend.app.open_url(&project.url())?;
            Ok(text(format!("Created new project: {}", project.title)))
        })
        .await
    }

    /// Update an existing todo in Things
    #[tool]
    async fn update_todo(&self, Parameters(todo): Parameters<UpdateTodo>) -> ToolResult {
        self.run(move |backend| {
            let token = backend.database()?.auth_token()?;
            backend.app.open_url(&todo.url(token.as_deref()))?;
            Ok(text(format!("Updated todo with ID: {}", todo.id)))
        })
        .await
    }

    /// Apply the same change to many to-dos in a single Things round-trip.
    ///
    /// Use for weekly-review style operations — e.g. "move every grocery item
    /// in my inbox to Shopping List", "tag this batch with 'next-quarter'",
    /// "complete all of these". One URL invocation replaces N sequential
    /// update_todo calls, which makes 20-task moves feel instant instead of
    /// taking minutes.
    ///
    /// All provided parameters apply to every id in 'ids'. For per-item
    /// changes use update_todo individually.
    #[tool]
    async fn bulk_update_todos(
        &self,
        Parameters(update): Parameters<BulkUpdateTodos>,
    ) -> ToolResult {
        if update.ids.is_empty() {
            return Ok(text("No items to update"));
        }
        if update.attributes().is_empty() {
            return Ok(text(
                "No changes specified — pass at least one attribute (list, tags, when, …).",
            ));
        }

        self.run(move |backend| {
            let Some(token) = backend.database()?.auth_token()? else {
                return Ok(text(
                    "THINGS_AUTH_TOKEN not configured. Bulk updates require it. \
                     Enable in Things → Settings → General → Manage.",
                ));
            };
            let url = json_command(&update.operations(), Some(&token));
            backend.app.open_url(&url)?;
            Ok(text(format!(
                "Submitted bulk update for {} todos",
                update.ids.len()
            )))
        })
        .await
    }

    /// Update an existing project in Things
    #[tool]
    async fn update_project(&self, Parameters(project): Parameters<UpdateProject>) -> ToolResult {
        self.run(move |backend| {
            let token = backend.database()?.auth_token()?;
            backend.app.open_url(&project.url(token.as_deref()))?;
            Ok(text(format!("Updated project with ID: {}", project.id)))
        })
        .await
    }

    /// Show a specific item or list in Things
    #[tool]
    async fn show_item(&self, Parameters(show): Parameters<Show>) -> ToolResult {
        self.run(move |backend| {
            backend.app.open_url(&show.url())?;
            Ok(text(format!("Showing item: {}", show.id)))
        })
        .await
    }

    /// Search for items in Things
    #[tool]
    async fn search_items(
        &self,
        Parameters(SearchItems { query }): Parameters<SearchItems>,
    ) -> ToolResult {
        self.run(move |backend| {
            backend.app.open_url(&url_scheme::search(&query))?;
            Ok(text(format!("Searching for '{query}'")))
        })
        .await
    }
}
