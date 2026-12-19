use std::{net::IpAddr, path::PathBuf, sync::Arc};

use anyhow::Context;
use clap::{Parser, ValueEnum};
use rmcp::{
    ServiceExt,
    transport::{
        stdio,
        streamable_http_server::{
            StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
        },
    },
};
use things_mcp::{ThingsServer, things::DATABASE_PATH_VARIABLE};
use tokio_util::sync::CancellationToken;

/// Model Context Protocol server for the Things 3 task manager.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Arguments {
    /// How MCP clients connect to the server.
    #[arg(
        long,
        env = "THINGS_MCP_TRANSPORT",
        value_enum,
        ignore_case = true,
        default_value_t = Transport::Stdio
    )]
    transport: Transport,

    /// Address the HTTP transport binds to.
    #[arg(long, env = "THINGS_MCP_HOST", default_value = "127.0.0.1")]
    host: String,

    /// Port the HTTP transport listens on.
    #[arg(long, env = "THINGS_MCP_PORT", default_value_t = 8000)]
    port: u16,

    /// `Host` header values the HTTP transport accepts, as hostnames or
    /// `host:port` pairs. Defaults to loopback names when bound to a loopback
    /// address, and to any host otherwise.
    #[arg(long, env = "THINGS_MCP_ALLOWED_HOSTS", value_delimiter = ',')]
    allowed_hosts: Vec<String>,

    /// Path to the Things database, if not in its usual place.
    #[arg(long, env = DATABASE_PATH_VARIABLE, value_name = "PATH")]
    database: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Transport {
    /// Standard input and output, for clients that launch the server themselves.
    Stdio,
    /// Streamable HTTP, served at `/mcp`.
    Http,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let arguments = Arguments::parse();

    // Standard output carries the protocol on the stdio transport, so logs
    // go to standard error.
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with_writer(std::io::stderr)
        .with_ansi(false)
        // A client that stops reading the log must not take the server down
        // with it, which reporting the failed write to standard error would.
        .log_internal_errors(false)
        .init();

    let server = ThingsServer::new(arguments.database.clone());
    match arguments.transport {
        Transport::Stdio => serve_stdio(server).await,
        Transport::Http => serve_http(server, &arguments).await,
    }
}

async fn serve_stdio(server: ThingsServer) -> anyhow::Result<()> {
    let service = server
        .serve(stdio())
        .await
        .context("cannot start the stdio transport")?;
    service.waiting().await?;
    Ok(())
}

async fn serve_http(server: ThingsServer, arguments: &Arguments) -> anyhow::Result<()> {
    let Arguments { host, port, .. } = arguments;
    let shutdown = CancellationToken::new();

    let mut config =
        StreamableHttpServerConfig::default().with_cancellation_token(shutdown.child_token());
    if !arguments.allowed_hosts.is_empty() {
        config = config.with_allowed_hosts(&arguments.allowed_hosts);
    } else if !is_loopback(host) {
        // Whoever binds to a public address means the server to be reached
        // under names only they know, so the loopback-only default would
        // lock every client out.
        tracing::warn!(
            "listening on {host}, which is not a loopback address: accepting requests for any \
             host name. Set THINGS_MCP_ALLOWED_HOSTS to restrict them"
        );
        config = config.disable_allowed_hosts();
    }

    let service = StreamableHttpService::new(
        move || Ok(server.clone()),
        Arc::new(LocalSessionManager::default()),
        config,
    );
    let router = axum::Router::new().nest_service("/mcp", service);
    let listener = tokio::net::TcpListener::bind((host.as_str(), *port))
        .await
        .with_context(|| format!("cannot listen on {host}:{port}"))?;
    tracing::info!(
        "serving MCP over HTTP at http://{}/mcp",
        listener.local_addr()?
    );

    axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            tokio::signal::ctrl_c().await.ok();
            shutdown.cancel();
        })
        .await?;
    Ok(())
}

fn is_loopback(host: &str) -> bool {
    host == "localhost"
        || host
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}
