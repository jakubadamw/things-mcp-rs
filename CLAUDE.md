# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Commands

### Development Setup
```bash
# Build
cargo build

# Run the MCP server (stdio transport, default)
cargo run

# Run with HTTP transport (served at /mcp)
THINGS_MCP_TRANSPORT=http cargo run
cargo run -- --transport http --port 8000

# Install the `things-mcp` binary into ~/.cargo/bin
cargo install --path .
```

### Testing

```bash
# Run all tests
cargo test

# Run the tests of one module
cargo test --lib url_scheme
cargo test --lib server::

# Run tests matching a pattern
cargo test logbook

# Run only the tests that launch the built binary (stdio + HTTP)
cargo test --test binary

# Lint and format; keep both clean
cargo clippy --all-targets
cargo fmt
```

Tests never touch a real Things installation: database tests build a temporary SQLite file from `tests/fixtures/schema.sql`, and write tools are given a `RecordingApp` that records the URLs and AppleScripts it is asked to run instead of running them. The suite therefore passes on Linux as well as macOS.

## Architecture Overview

This is a Model Context Protocol (MCP) server, written in Rust, that bridges MCP clients with the Things 3 task management app on macOS. It is a rewrite of the Python `hald/things-mcp`; tool names, parameters and output are kept identical to it. The crate is a library (`things_mcp`) plus a binary (`things-mcp`).

1. **src/main.rs** - The binary
   - `clap` options, each also settable by environment variable: `--transport` (`THINGS_MCP_TRANSPORT`), `--host`, `--port`, `--allowed-hosts`, `--database` (`THINGSDB`)
   - Logs with `tracing` to standard error (standard output carries the protocol on stdio)
   - stdio transport by default; streamable HTTP at `/mcp` via `axum`, with a `Host` allowlist against DNS rebinding

2. **src/server/** - MCP server implementation using `rmcp`, the official Rust SDK (26 tools)
   - `mod.rs` - `ThingsServer`, the `Backend` (database path + `ThingsApp`), and `run`, which moves blocking database work onto a blocking thread and turns failures into tool errors
   - `read.rs` - 17 read tools: list views, todos/projects/areas/tags/headings, search, logbook, recent, tag usage. Implements Someday project filtering to match Things UI behaviour
   - `write.rs` - 9 write tools: add/update todos and projects, bulk update, show, search, and Area create/update (Areas have create/read/update — no delete by design)
   - `pagination.rs` - **Pagination + structured responses**: the 16 list/search read tools accept optional `limit`/`offset` and return a `CallToolResult` carrying both a human-readable text block and `structured_content` shaped `{items, count, total, offset, limit}`. `Pagination::validate` checks the arguments before any database access; `paginate` builds the result; `rejected` (in `mod.rs`) wraps validation errors as text plus `{"error": …}`. `get_tag_usage` intentionally returns text only
   - Tools are declared with `#[tool]` in two `#[tool_router]` impl blocks; a tool's doc comment is its description, and its parameter struct (`Deserialize` + `JsonSchema`) is its input schema, with field doc comments as parameter descriptions

3. **src/things/** - Reading the Things SQLite database (a port of things.py 1.1.0)
   - `database.rs` - Locating and opening the database (read-only), version check, auth token, list views (`inbox`, `today`, `upcoming`, …), areas, tags, lookup by UUID
   - `query.rs` - `TaskQuery` and its SQL: filters, date filters (`DateFilter`), periods, Things' packed date and time encodings. Values are always bound as parameters, never spliced into SQL
   - `model.rs` - `Task`, `Area`, `Tag`, `ChecklistItem`; their `Serialize` output is the structured content, with the same field names and order as things.py's dicts

4. **src/url_scheme.rs** - Things URL scheme
   - Request structs (`AddTodo`, `UpdateTodo`, …) that double as tool parameter schemas and build `things:///…` URLs
   - Bulk updates go through the `things:///json` command
   - Handles authentication tokens for update operations

5. **src/app.rs** - Talking to the Things app
   - `ThingsApp` trait, so tests can substitute a recorder; `MacThingsApp` is the real one
   - Opens URLs with `open -g` (via `osascript`, falling back to `open` directly) so Things stays in the background
   - `add_area`/`update_area` use AppleScript since the Things URL scheme has no area commands; all user-supplied strings are escaped (`\` then `"`) before being embedded in the AppleScript string literal to prevent injection, and `osascript` is invoked with an argument list (no shell)

6. **src/formatters.rs** - Data formatting utilities
   - Converts Things database objects to human-readable text
   - Handles nested data (projects within areas, checklist items, etc.)

7. **Tests** (214 tests)
   - **src/test_support.rs** - `Fixture` (temporary Things database with builders for tasks, areas, tags, checklists) and `RecordingApp`
   - **src/things/tests.rs**, **src/things/query.rs** - Database queries and filters
   - **src/url_scheme/tests.rs** - URL construction
   - **src/formatters/tests.rs** - Data formatting
   - **src/server/tests.rs** - Every tool, called by name with JSON arguments through an in-process MCP client (pagination, structured-content shape, Someday filtering, logbook, headings, bulk updates, …)
   - **tests/binary.rs** - Launches the built binary: MCP over stdio, MCP over HTTP, `Host` allowlist, CLI options

## Key Implementation Details

- Reads use `rusqlite` (bundled SQLite) directly on the Things database, opened read-only
- Write operations use the Things URL scheme API, except Area create/update which use AppleScript (`osascript`)
- `rmcp` provides the MCP protocol implementation; `jiff` handles dates and times (local-time strings, as things.py produces)
- Read tools return text + `structured_content`; write/report tools return text only
- Validation problems (bad pagination, unknown project UUID, bad period) are ordinary results carrying `{"error": …}`; real failures (database unavailable, unknown tag, Things not responding) are results with `is_error` set and text starting `Error: `
- Blank optional string arguments are treated as absent
- **Someday Project Filtering**: Tasks from Someday projects are filtered out of Today, Upcoming, and Anytime views to match the Things UI behavior and reduce clutter
- Supports both stdio (default) and HTTP transport modes
- **Naming**: this is an unofficial project. The server identifies itself as `things-mcp` / "Things MCP (unofficial)" (`get_info` in `src/server/mod.rs`), never as plain "Things"; keep the "not affiliated with or endorsed by Cultured Code" wording in the README, manifest and server description
- **Licensing**: the project is MIT, but `database.rs`, `query.rs`, `model.rs` and `mod.rs` in `src/things/` derive from things.py (Apache 2.0, see `LICENSE-APACHE`). Keep the notice at the top of those files, and add it to any new file translated from things.py
- Keep `cargo clippy --all-targets` and `cargo fmt` clean; prefer `itertools` adaptors over hand-written loops where they read better

## Things URL Scheme Authentication

For update operations, the server automatically reads the auth-token from the Things database (`TMSettings`) and includes it. This allows updating existing items without user intervention.
