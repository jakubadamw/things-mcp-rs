//! Runs the installed binary the way MCP clients do, against a small Things
//! database built from the fixture schema.

use std::{path::Path, process::Stdio, time::Duration};

use rmcp::{
    ServiceExt,
    model::CallToolRequestParams,
    transport::{ConfigureCommandExt, TokioChildProcess},
};
use rusqlite::Connection;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
    process::Command,
    time::timeout,
};

const BINARY: &str = env!("CARGO_BIN_EXE_things-mcp");
const PATIENCE: Duration = Duration::from_secs(30);

/// Creates a Things database holding one Inbox to-do, and returns the
/// directory that owns it.
fn database() -> TempDir {
    let directory = TempDir::new().unwrap();
    let connection = Connection::open(directory.path().join("main.sqlite")).unwrap();
    connection
        .execute_batch(include_str!("fixtures/schema.sql"))
        .unwrap();
    connection
        .execute(
            r#"INSERT INTO TMTask ("uuid", "type", "status", "trashed", "start", "title", "index",
                                   "creationDate", "userModificationDate")
               VALUES ('inbox-todo', 0, 0, 0, 0, 'Read the post', 0, 1700000000, 1700000000)"#,
            [],
        )
        .unwrap();
    directory
}

fn database_path(directory: &TempDir) -> impl AsRef<Path> {
    directory.path().join("main.sqlite")
}

#[tokio::test]
async fn serves_tools_over_stdio() {
    let directory = database();
    let transport = TokioChildProcess::new(Command::new(BINARY).configure(|command| {
        command
            .env("THINGSDB", database_path(&directory).as_ref())
            .env_remove("THINGS_MCP_TRANSPORT");
    }))
    .unwrap();
    let client = timeout(PATIENCE, ().serve(transport))
        .await
        .expect("the server answers in time")
        .expect("the handshake succeeds");

    let tools = client.list_all_tools().await.unwrap();
    assert_eq!(tools.len(), 26);

    let result = client
        .call_tool(CallToolRequestParams::new("get_inbox"))
        .await
        .unwrap();
    let text = &result.content[0].as_text().unwrap().text;
    assert!(
        text.starts_with("Title: Read the post\nUUID: inbox-todo\n"),
        "{text}"
    );
    assert_eq!(
        result.structured_content.unwrap()["items"][0]["title"],
        "Read the post"
    );

    client.cancel().await.unwrap();
}

/// The server running on the HTTP transport, on a port of the system's
/// choosing. Killed when dropped.
struct HttpServer {
    _process: tokio::process::Child,
    _database: TempDir,
    port: u16,
}

impl HttpServer {
    async fn start() -> Self {
        let database = database();
        let mut process = Command::new(BINARY)
            .args(["--transport", "http", "--port", "0"])
            .env("THINGSDB", database_path(&database).as_ref())
            .env_remove("THINGS_MCP_HOST")
            .env_remove("THINGS_MCP_ALLOWED_HOSTS")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();

        // The server logs the address it listens on once it is ready.
        let mut log = BufReader::new(process.stderr.take().unwrap()).lines();
        let port = timeout(PATIENCE, async {
            while let Some(line) = log.next_line().await.unwrap() {
                if let Some((_, rest)) = line.split_once("http://127.0.0.1:") {
                    let port = rest.split('/').next().unwrap();
                    return port.parse().unwrap();
                }
            }
            panic!("the server exited without announcing its address");
        })
        .await
        .expect("the server starts in time");

        Self {
            _process: process,
            _database: database,
            port,
        }
    }

    /// Posts a JSON-RPC message to `/mcp` and returns the raw response, read
    /// until `until` appears in it or the server closes the connection.
    async fn post(&self, host: &str, message: &Value, until: &str) -> String {
        let body = message.to_string();
        let request = format!(
            "POST /mcp HTTP/1.1\r\n\
             Host: {host}\r\n\
             Content-Type: application/json\r\n\
             Accept: application/json, text/event-stream\r\n\
             Content-Length: {}\r\n\
             Connection: close\r\n\r\n{body}",
            body.len()
        );
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).await.unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();

        let mut response = Vec::new();
        timeout(PATIENCE, async {
            let mut chunk = [0; 4096];
            loop {
                let read = stream.read(&mut chunk).await.unwrap();
                response.extend_from_slice(&chunk[..read]);
                if read == 0 || String::from_utf8_lossy(&response).contains(until) {
                    break;
                }
            }
        })
        .await
        .expect("the server responds in time");
        String::from_utf8_lossy(&response).into_owned()
    }
}

fn initialize() -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "test", "version": "0"},
        },
    })
}

#[tokio::test]
async fn serves_mcp_over_http() {
    let server = HttpServer::start().await;

    let response = server
        .post(
            &format!("127.0.0.1:{}", server.port),
            &initialize(),
            r#""serverInfo""#,
        )
        .await;

    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.contains(r#""name":"things-mcp""#), "{response}");
}

#[tokio::test]
async fn http_transport_refuses_unexpected_host_names() {
    let server = HttpServer::start().await;

    // What a DNS-rebinding page would send: the right address, under a
    // name of the attacker's own.
    let response = server
        .post("attacker.example", &initialize(), "\r\n\r\n")
        .await;

    assert!(response.starts_with("HTTP/1.1 403"), "{response}");
}

#[test]
fn reports_its_version() {
    let output = std::process::Command::new(BINARY)
        .arg("--version")
        .output()
        .unwrap();

    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        concat!("things-mcp ", env!("CARGO_PKG_VERSION"), "\n")
    );
}

#[test]
fn rejects_an_unknown_transport() {
    let output = std::process::Command::new(BINARY)
        .args(["--transport", "carrier-pigeon"])
        .output()
        .unwrap();

    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("possible values: stdio, http"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
