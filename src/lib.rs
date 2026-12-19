//! A [Model Context Protocol](https://modelcontextprotocol.io) server for the
//! [Things 3](https://culturedcode.com/things) task manager on macOS.
//!
//! Reads go straight to the Things SQLite database ([`things`]); writes go
//! through the Things URL scheme ([`url_scheme`]) or, where that falls short,
//! AppleScript ([`app`]).

pub mod app;
pub mod formatters;
pub mod server;
pub mod things;
pub mod url_scheme;

#[cfg(test)]
mod test_support;

pub use server::ThingsServer;
