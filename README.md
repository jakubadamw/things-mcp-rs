# Things MCP Server

This [Model Context Protocol (MCP)](https://modelcontextprotocol.io/introduction) server lets you use ChatGPT, Codex, Claude Desktop, and other MCP clients to interact with your task management data in [Things 3](https://culturedcode.com/things) from Cultured Code. You can ask your assistant to create tasks, analyze projects, help manage priorities, and more.

It is written in Rust and installs as a single self-contained binary, `things-mcp`: no interpreter, package manager or virtual environment is needed to run it. It reads the Things database directly and writes through the [Things URL Scheme](https://culturedcode.com/things/help/url-scheme/).

This is a Rust rewrite of the original Python [things-mcp](https://github.com/hald/things-mcp) by Hal Dick; its database layer is a port of the [things.py](https://github.com/thingsapi/things.py) library. Tool names, parameters and output are the same as the Python server's.

> [!NOTE]
> This is an unofficial, independent project. It is not affiliated with or endorsed by Cultured Code. Things is a trademark of Cultured Code GmbH & Co. KG.

## Support the Project

If you find this project helpful, consider supporting the author of the original project:

[![ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/haldick)

## Features

- Access to all major Things lists (Inbox, Today, Upcoming, etc.)
- Project and area management
- Tag operations
- Advanced search capabilities
- Recent items
- Detailed item information including checklists
- Support for nested data (projects within areas, todos within projects)
- Someday project filtering: tasks in Someday projects are automatically excluded from Today, Upcoming, and Anytime views, matching Things UI behavior


## Installation

### Prerequisites
- macOS (Things 3 is Mac-only)
- Things 3 app with "Enable Things URLs" turned on (Settings → General)
- An MCP client, such as the ChatGPT desktop app, Codex, Claude Desktop, or Claude Code
- A [Rust toolchain](https://www.rust-lang.org/tools/install), version 1.89 or newer, to build the server. Install it with [rustup](https://rustup.rs)

### Install with Cargo (Any MCP Client)

From a checkout of this repository:

```bash
git clone https://github.com/jakubadamw/things-mcp-rs
```

```bash
cd things-mcp-rs
```

```bash
cargo install --path .
```

Or, without cloning first:

```bash
cargo install --git https://github.com/jakubadamw/things-mcp-rs
```

Either way the `things-mcp` binary lands in `~/.cargo/bin`, which `rustup` puts on your `PATH`. Check it with:

```bash
things-mcp --version
```

Configure your MCP client to run `things-mcp`, with no arguments. Apps launched from the Dock or Finder do not see your shell's `PATH`, so give them the full path instead, as printed by `which things-mcp` (typically `/Users/USERNAME/.cargo/bin/things-mcp`).

### Claude Desktop

#### Option 1: Manual Config

1. Go to **Claude → Settings → Developer → Edit Config**
2. Add the Things server, with the full path to the binary:

```json
{
  "mcpServers": {
    "things": {
      "command": "/Users/USERNAME/.cargo/bin/things-mcp"
    }
  }
}
```

3. Save and restart Claude Desktop

#### Option 2: MCPB Bundle

Build a `.mcpb` bundle that carries the binary inside it, then double-click it to install:

```bash
./build_mcpb.sh
```

The bundle is written to `dist/`. Building it needs the `mcpb` packer (`npm install -g @anthropic-ai/mcpb`).

### Claude Code

```bash
claude mcp add things -- things-mcp
```

To make it available globally (across all projects), add `-s user`:
```bash
claude mcp add -s user things -- things-mcp
```

### ChatGPT Desktop and Codex

The ChatGPT desktop app, Codex CLI, and Codex IDE extension share the same local MCP configuration. The quickest way to add Things MCP is with the Codex CLI:

```bash
codex mcp add things -- things-mcp
```

Confirm that the server is configured:

```bash
codex mcp list
```

You can also configure it in the ChatGPT desktop app:

1. Open **Settings → MCP servers**
2. Select **Add server**
3. Enter `things` as the name, choose **STDIO**, and enter the result of `which things-mcp` as the command to launch (should look similar to /Users/USERNAME/.cargo/bin/things-mcp)
4. Leave the arguments empty
5. Save the server and select **Restart**

> [!IMPORTANT]
> When using the ChatGPT desktop client, you must use **Work** mode to access Things MCP. Select **ChatGPT** from the top-left menu, then choose **Work** from the toggle at the top of the page. Regular **Chat** mode does not use locally configured MCP tools. You can also select the separate **Codex** view, which shares the same MCP configuration.

In ChatGPT Work or Codex, type `/mcp` to check that the Things server is connected, then try asking, "What's in my Things inbox?"

This local setup does not work in ChatGPT on the web because the web client does not read local Codex MCP configuration. See [OpenAI's MCP documentation](https://developers.openai.com/codex/mcp/) and [ChatGPT Work and Codex](https://help.openai.com/en/articles/20001275-chatgpt-work-and-codex) for current availability and interface details.

### Verify it's working

After installation:
- If using Claude Desktop, you should see "Things MCP" in the "Search and tools" list
- If using ChatGPT Work or Codex, type `/mcp` and confirm that the Things server is connected
- Try asking: "What's in my Things inbox?"

### Sample Usage with Claude Desktop
* "What's on my todo list today?"
* "Create a todo to pack for my beach vacation next week, include a packing checklist."
* "Evaluate my current todos using the Eisenhower matrix."
* "Help me conduct a GTD-style weekly review using Things."
* "Show me tasks that haven't been modified in over a month."

#### Tips
* Create a project in Claude with custom instructions that explains how you use Things and organize areas, projects, tags, etc. Tell Claude what information you want included when it creates a new task (eg asking it to include relevant details in the task description might be helpful).
* Try adding another MCP server that gives Claude access to your calendar. This will let you ask Claude to block time on your calendar for specific tasks, create todos from upcoming calendar events (eg prep for a meeting), etc.
* Use task ages to identify stale items: "Which tasks in my Anytime list are older than 2 weeks?"


## Available Tools

### List Views
- `get_inbox` - Get todos from Inbox
- `get_today` - Get todos due today
- `get_upcoming` - Get upcoming todos
- `get_anytime` - Get todos from Anytime list
- `get_someday` - Get todos from Someday list, including tasks in Someday projects
- `get_logbook` - Get completed and canceled todos, optionally for one project
- `get_trash` - Get trashed todos

### Basic Operations
- `get_todos` - Get todos, optionally filtered by project
- `get_projects` - Get all projects
- `get_areas` - Get all areas
- `get_headings` - Get headings, optionally for one project

### Tag Operations
- `get_tags` - Get all tags
- `get_tagged_items` - Get items with a specific tag
- `get_tag_usage` - Report how many items use each tag, sorted by usage; flag unused tags for cleanup

### Search Operations
- `search_todos` - Simple search by title/notes
- `search_advanced` - Advanced search with multiple filters

### Time-based Operations
- `get_recent` - Get open items created within a rolling time window

### Things URL Scheme Operations
- `add_todo` - Create a new todo
- `add_project` - Create a new project
- `add_area` - Create a new Area (via AppleScript; Things URL scheme has no add_area command)
- `update_area` - Update an existing Area: rename or set tags (via AppleScript)
- `update_todo` - Update an existing todo
- `bulk_update_todos` - Apply the same update to many todos in a single operation
- `update_project` - Update an existing project
- `show_item` - Show a specific item or list in Things
- `search_items` - Search for items in Things

## Tool Parameters

### Pagination (most read tools)
The list/search read tools (`get_inbox`, `get_today`, `get_upcoming`, `get_anytime`, `get_someday`, `get_logbook`, `get_trash`, `get_todos`, `get_projects`, `get_areas`, `get_tags`, `get_tagged_items`, `get_headings`, `search_todos`, `search_advanced`, `get_recent`) accept optional pagination:
- `limit` - Maximum number of items to return (default: all; `get_logbook` defaults to 50)
- `offset` - Number of items to skip from the start (default: 0)

When neither is set, output is unchanged. When set, a `Showing X-Y of Z items` header is prepended so you know how much more there is. An `offset` past the end is reported distinctly from an empty result.

These same read tools also return **structured content** alongside the human-readable text: MCP clients receive the raw items as JSON objects, plus `count`/`total`/`offset`/`limit` under `structuredContent`, so data can be consumed programmatically without parsing the formatted text.

### get_todos
- `project_uuid` (optional) - Filter todos by project
- `include_items` (optional, default: true) - Include checklist items

### get_projects / get_areas / get_tags
- `include_items` (optional, default: false) - Include contained items

### search_advanced
- `status` - Filter by status (incomplete/completed/canceled)
- `start_date` - Filter by start date (YYYY-MM-DD)
- `deadline` - Filter by deadline (YYYY-MM-DD)
- `tag` - Filter by tag
- `area` - Filter by area UUID
- `stop_date` - Filter by completion/cancellation date (YYYY-MM-DD, optionally with an operator such as '>=2024-01-01', or 'past'/'future')
- `project` - Filter by project UUID (includes items under the project's headings)
- `type` - Filter by item type (to-do/project/heading)
- `last` - Filter by creation date (e.g., '3d' for last 3 days, '1w' for last week)

### get_recent
- `period` (required) - Rolling window back from now (e.g., '1d' = the last 24 hours, '1w', '2m', '1y'); months ≈ 30 days, years ≈ 365 days. Returns open (incomplete) items only, newest first

### get_logbook
- `period` (optional, default: '7d') - Look-back window by completion date. Accepts `d`/`w`/`m`/`y` (e.g., '3d', '1w', '2m', '1y'); months ≈ 30 days, years ≈ 365 days
- `limit` (optional, default: 50) - Maximum number of items to return
- `project_uuid` (optional) - Only return items from this project, including items under its headings

Returns both completed and canceled items; each item's `status` tells them apart.

### get_tag_usage
- `only_unused` (optional, default: false) - Return only tags that no item references (cleanup candidates)

### update_todo (checklist & tags)
- `tags` - Replace all tags on the todo
- `add_tags` - Append tags without removing existing ones
- `checklist_items` - Replace the entire checklist with this list; pass an empty list (`[]`) to clear it. Omit it to leave the checklist unchanged
- `prepend_checklist_items` - Add these items to the top of the checklist
- `append_checklist_items` - Add these items to the bottom of the checklist

### bulk_update_todos
Applies the same change to every todo in `ids` in a single operation. Requires the Things auth token to be enabled (Things → Settings → General → Enable Things URLs → Manage); the server reads it automatically.
- `ids` (required) - List of todo UUIDs to update
- `list` / `list_id` - Move all into a project/area (by title or UUID)
- `tags` / `add_tags` - Replace or append tags on all
- `when` - Reschedule all (keyword or YYYY-MM-DD)
- `deadline` - Set deadline on all (YYYY-MM-DD)
- `heading` / `heading_id` - Move all under a heading (by title or UUID)
- `completed` / `canceled` - Mark all completed or canceled

### Scheduling with Reminders (add_todo, add_project, update_todo, update_project)
- `when` - Accepts multiple formats:
  - Keywords: `today`, `tomorrow`, `evening`, `anytime`, `someday`
  - Date: `YYYY-MM-DD` (e.g., `2024-01-15`)
  - DateTime with reminder: `YYYY-MM-DD@HH:MM` (e.g., `2024-01-15@14:30`)

## Troubleshooting

If it's not working:

1. **Make sure Things 3 is installed and has been opened at least once**
   - The Things database needs to exist for the server to work

2. **Check that "Enable Things URLs" is turned on**
   - Open Things → Settings → General → Enable Things URLs

3. **Your MCP client can't find `things-mcp`**
   - Apps launched from the Dock or Finder do not inherit your shell's `PATH`. Use the full path to the binary in your config. Find it with `which things-mcp` (typically `/Users/USERNAME/.cargo/bin/things-mcp`)

4. **The server can't find the Things database**
   - It looks in the Things group container under `~/Library/Group Containers`. If your database lives elsewhere, point the server at its `main.sqlite` with the `THINGSDB` environment variable or the `--database` option

5. **See what the server is doing**
   - The server logs to standard error. Set `RUST_LOG=debug` in its environment for more detail

## Development

### Building and Running

```bash
# Build and run the server (stdio transport, default)
cargo run

# Run with HTTP transport
cargo run -- --transport http

# Install the binary into ~/.cargo/bin
cargo install --path .
```

### Running Tests

The project includes a comprehensive test suite. Unit tests build small Things databases from `tests/fixtures/schema.sql`, so they run on any platform and do not need Things installed; nothing is sent to the Things app.

```bash
# Run all tests
cargo test

# Run the tests of one module
cargo test --lib url_scheme

# Run tests matching a pattern
cargo test logbook

# Run only the tests that launch the built binary
cargo test --test binary

# Lint and format
cargo clippy --all-targets
cargo fmt
```

### MCP Integration Test

The project includes an integration test plan that can be executed by Claude (via Claude Cowork or Claude Code) to verify all MCP tools work correctly against a live Things database.

See [`docs/mcp_integration_test_plan.md`](docs/mcp_integration_test_plan.md) for the full test plan.

### Project Structure

```
things-mcp-rs/
├── src/
│   ├── main.rs          # The things-mcp binary: options, logging, transports
│   ├── lib.rs           # Library root
│   ├── server/          # MCP server implementation
│   │   ├── mod.rs       # Server type and shared helpers
│   │   ├── read.rs      # Read tools (lists, search, tags, logbook)
│   │   ├── write.rs     # Write tools (add, update, show)
│   │   ├── pagination.rs# limit/offset handling and the result envelope
│   │   └── tests.rs     # Tool tests, run through an in-process MCP client
│   ├── things/          # Reading the Things database (a port of things.py)
│   │   ├── database.rs  # Opening the database; lists, areas, tags
│   │   ├── query.rs     # Task queries and filters
│   │   ├── model.rs     # Tasks, areas, tags, checklist items
│   │   └── tests.rs
│   ├── url_scheme.rs    # Things URL scheme implementation
│   ├── app.rs           # Talking to the Things app (open, AppleScript)
│   ├── formatters.rs    # Data formatting utilities
│   └── test_support.rs  # Fixture database and recording app for tests
├── tests/
│   ├── binary.rs        # Launches the binary over stdio and HTTP
│   └── fixtures/schema.sql  # The Things tables the server reads
├── docs/                # Documentation
│   └── mcp_integration_test_plan.md  # Claude-executable integration test
├── manifest.json        # MCPB package manifest
├── build_mcpb.sh        # MCPB package build script
├── Cargo.toml           # Package metadata and dependencies
├── Cargo.lock           # Locked dependency versions
├── LICENSE              # MIT License
├── LICENSE-APACHE       # Apache License 2.0, for the code derived from things.py
└── .env.example         # Sample environment configuration
```

### HTTP Transport

By default, the server uses stdio transport for communication with MCP clients. For remote access scenarios, you can run the server with HTTP transport. It then serves MCP (streamable HTTP) at `/mcp`.

#### Configuration

Each setting can be given as an environment variable or as a command-line option:

| Variable | Option | Default | Description |
|----------|--------|---------|-------------|
| `THINGS_MCP_TRANSPORT` | `--transport` | `stdio` | Transport type: `stdio` or `http` |
| `THINGS_MCP_HOST` | `--host` | `127.0.0.1` | HTTP server bind address |
| `THINGS_MCP_PORT` | `--port` | `8000` | HTTP server port |
| `THINGS_MCP_ALLOWED_HOSTS` | `--allowed-hosts` | see below | Comma-separated `Host` header values to accept |
| `THINGSDB` | `--database` | found automatically | Path to the Things `main.sqlite` |

When bound to a loopback address the server only answers requests addressed to `localhost`, `127.0.0.1` or `::1`, which protects it from DNS-rebinding attacks by web pages. When bound to any other address it accepts every host name unless `THINGS_MCP_ALLOWED_HOSTS` says otherwise.

> [!WARNING]
> The HTTP transport has no authentication. Anyone who can reach the port can read and change your Things data, so bind to a non-loopback address only on a network you trust.

#### Example

```bash
THINGS_MCP_TRANSPORT=http THINGS_MCP_HOST=0.0.0.0 THINGS_MCP_PORT=8000 things-mcp
```

The same, with options, and restricted to one host name:

```bash
things-mcp --transport http --host 0.0.0.0 --port 8000 --allowed-hosts my-mac.local:8000
```

See `.env.example` for the available variables. The server does not read `.env` files itself; export the variables in the environment it is launched from.

## License

Things MCP is released under the [MIT License](LICENSE).

The database reader in `src/things/` is derived from [things.py](https://github.com/thingsapi/things.py), copyright Alexander Willner and Michael Belfrage, and is used under the [Apache License 2.0](LICENSE-APACHE). Those files carry a notice saying so. The crate as a whole is therefore `MIT AND Apache-2.0`.
