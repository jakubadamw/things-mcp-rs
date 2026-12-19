// Derived from things.py (https://github.com/thingsapi/things.py), version 1.1.0,
// Copyright 2026 Alexander Willner & Michael Belfrage, licensed under the
// Apache License, Version 2.0. A copy of that licence is in LICENSE-APACHE at
// the root of this repository.
//
// This file has been changed from the original: it is a translation of parts
// of things.py from Python to Rust, made in December 2026 for things-mcp.

//! A reader for the Things 3 database, ported from
//! [things.py](https://github.com/thingsapi/things.py).
//!
//! Things keeps its data in a SQLite file that other programs may read but
//! must never write; changes go through the app's URL scheme instead (see
//! [`crate::url_scheme`]).

use std::{io, path::PathBuf};

mod database;
mod model;
mod query;

pub use database::{DATABASE_PATH_VARIABLE, Database, default_database_path};
pub use model::{Area, Checklist, ChecklistItem, Item, Start, Status, Tag, Task, TaskType};
pub use query::{
    Comparator, DateFilter, Order, Period, PeriodUnit, TaskQuery, parse_argument, parse_variant,
};

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cannot locate the Things database: no home directory")]
    NoHomeDirectory,

    #[error(
        "cannot read the Things data folder {}: {source}. \
         On macOS, the application running this server may need Full Disk Access",
        path.display()
    )]
    Inaccessible { path: PathBuf, source: io::Error },

    #[error(
        "cannot open the Things database at {}: {source}. \
         Is Things 3 installed, and has it been opened at least once?",
        path.display()
    )]
    Open {
        path: PathBuf,
        source: rusqlite::Error,
    },

    #[error("cannot read the Things database version: {0}")]
    MalformedVersion(#[source] plist::Error),

    #[error(
        "the Things database is in an older format (version {0}); \
         update Things to 3.17.4 or later"
    )]
    UnsupportedVersion(u64),

    #[error("Invalid {parameter} argument: '{value}'. {reason}")]
    InvalidArgument {
        parameter: &'static str,
        value: String,
        reason: String,
    },

    #[error("Unrecognized tag: '{tag}'. Valid tags are: {}", known.join(", "))]
    UnknownTag { tag: String, known: Vec<String> },

    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
}

#[cfg(test)]
mod tests;
