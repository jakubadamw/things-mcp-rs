//! The MCP server: tools that read the Things database and drive the app.

use std::{path::PathBuf, sync::Arc};

use rmcp::{
    ErrorData, ServerHandler,
    handler::server::router::tool::ToolRouter,
    model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig},
    tool_handler,
};
use serde_json::json;

use crate::{
    app::{MacThingsApp, ThingsApp},
    things::{self, Database},
};

mod pagination;
mod read;
mod write;

#[cfg(test)]
mod tests;

/// What every tool returns: a result for the client, or a protocol error.
type ToolResult = Result<CallToolResult, ErrorData>;

/// An MCP server for Things 3.
#[derive(Clone)]
pub struct ThingsServer {
    backend: Backend,
    tool_router: ToolRouter<Self>,
}

/// Where the tools get their data from and send their changes to.
#[derive(Clone)]
struct Backend {
    /// The database to read, or `None` to locate it afresh on every call.
    database_path: Option<PathBuf>,
    app: Arc<dyn ThingsApp>,
}

impl Backend {
    /// Opens the database. A connection lives for one tool call, so each
    /// call sees what Things has most recently written.
    fn database(&self) -> things::Result<Database> {
        match &self.database_path {
            Some(path) => Database::open(path),
            None => Database::open_default(),
        }
    }
}

impl ThingsServer {
    /// A server for the Things app on this Mac, reading the database at
    /// `database_path` or, if `None`, wherever Things keeps it.
    pub fn new(database_path: Option<PathBuf>) -> Self {
        Self::with_app(database_path, Arc::new(MacThingsApp))
    }

    /// A server that sends its changes to `app`.
    pub fn with_app(database_path: Option<PathBuf>, app: Arc<dyn ThingsApp>) -> Self {
        Self {
            backend: Backend { database_path, app },
            tool_router: Self::read_router() + Self::write_router(),
        }
    }

    /// Runs a tool's blocking work (SQLite queries, subprocesses) off the
    /// async runtime. Failures become error results the client can read,
    /// rather than opaque protocol errors.
    async fn run<F>(&self, work: F) -> ToolResult
    where
        F: FnOnce(&Backend) -> anyhow::Result<CallToolResult> + Send + 'static,
    {
        let backend = self.backend.clone();
        let outcome = tokio::task::spawn_blocking(move || work(&backend))
            .await
            .map_err(|error| ErrorData::internal_error(format!("tool panicked: {error}"), None))?;

        Ok(outcome.unwrap_or_else(|error| {
            tracing::warn!("tool failed: {error:#}");
            CallToolResult::error(vec![ContentBlock::text(format!("Error: {error:#}"))])
        }))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for ThingsServer {
    /// How the server introduces itself to clients: as this project, by its
    /// own name, and not as the Things app or anything of its makers'.
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(
            Implementation::new(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"))
                .with_title("Things MCP (unofficial)")
                .with_description(
                    "Unofficial Model Context Protocol server for the Things 3 task manager. \
                     Not affiliated with or endorsed by Cultured Code.",
                )
                .with_website_url(env!("CARGO_PKG_REPOSITORY")),
        )
    }
}

/// A plain-text result.
fn text(message: impl Into<String>) -> CallToolResult {
    CallToolResult::success(vec![ContentBlock::text(message.into())])
}

/// The result for arguments that cannot be acted upon: the message as text,
/// and as `{"error": …}` for clients that read structured content.
fn rejected(message: impl Into<String>) -> CallToolResult {
    let message = message.into();
    let mut result = text(message.clone());
    result.structured_content = Some(json!({ "error": message }));
    result
}

/// `Some` unless the argument is missing or blank, which clients often send
/// to mean "not specified".
fn given(argument: &Option<String>) -> Option<&str> {
    argument.as_deref().filter(|value| !value.is_empty())
}
