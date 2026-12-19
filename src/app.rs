//! Talks to the running Things app: opening URL scheme commands, and
//! AppleScript for the few operations the URL scheme lacks.

use std::{
    io,
    process::{Command, Output},
};

use itertools::Itertools;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cannot run {program}: {source}")]
    Spawn {
        program: &'static str,
        source: io::Error,
    },

    #[error("{program} failed ({status}): {stderr}")]
    Failed {
        program: &'static str,
        status: std::process::ExitStatus,
        stderr: String,
    },
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// The side effects the server has on the Things app. A trait so that tests
/// can observe them instead of driving a real app.
pub trait ThingsApp: Send + Sync {
    /// Hands a `things:///` URL to Things without bringing it to the foreground.
    fn open_url(&self, url: &str) -> Result<()>;

    /// Runs an AppleScript and returns what it printed.
    fn run_applescript(&self, script: &str) -> Result<String>;
}

/// The Things app on this Mac.
#[derive(Debug, Clone, Copy, Default)]
pub struct MacThingsApp;

impl ThingsApp for MacThingsApp {
    fn open_url(&self, url: &str) -> Result<()> {
        // `open -g` opens the URL in the background. It is first tried from
        // within AppleScript, and directly should that fail. `quoted form of`
        // has AppleScript quote the URL for the shell, whatever it contains.
        let script = open_url_script(url);
        match self.run_applescript(&script) {
            Ok(_) => Ok(()),
            Err(_) => run("open", &["-g", url]).map(drop),
        }
    }

    fn run_applescript(&self, script: &str) -> Result<String> {
        let output = run("osascript", &["-e", script])?;
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }
}

/// Runs a program directly, without a shell, and fails unless it succeeds.
fn run(program: &'static str, arguments: &[&str]) -> Result<Output> {
    let output = Command::new(program)
        .args(arguments)
        .output()
        .map_err(|source| Error::Spawn { program, source })?;
    if output.status.success() {
        Ok(output)
    } else {
        Err(Error::Failed {
            program,
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        })
    }
}

/// AppleScript that opens a URL in the background.
fn open_url_script(url: &str) -> String {
    format!(
        r#"do shell script "open -g " & quoted form of "{}""#,
        escape_applescript(url)
    )
}

/// Escapes text for use inside a double-quoted AppleScript string literal,
/// so that user-supplied text cannot break out of it.
fn escape_applescript(text: &str) -> String {
    text.replace('\\', r"\\").replace('"', r#"\""#)
}

/// AppleScript that creates an area and returns its UUID.
///
/// The Things URL scheme has no command for creating areas.
pub fn add_area_script(title: &str) -> String {
    format!(
        "tell application \"Things3\"\n  \
           set newArea to make new area with properties {{name:\"{}\"}}\n  \
           return id of newArea\n\
         end tell",
        escape_applescript(title)
    )
}

/// AppleScript that renames an area and/or replaces its tags, or `None` when
/// there is nothing to change.
///
/// Things only applies tags that already exist. There is deliberately no
/// counterpart for deleting an area: that also deletes every project in it,
/// irrecoverably.
pub fn update_area_script(
    area_id: &str,
    title: Option<&str>,
    tags: Option<&[String]>,
) -> Option<String> {
    let statements = [
        title.map(|title| format!(r#"set name of theArea to "{}""#, escape_applescript(title))),
        tags.map(|tags| {
            format!(
                r#"set tag names of theArea to "{}""#,
                escape_applescript(&tags.join(","))
            )
        }),
    ];
    let mut statements = statements.into_iter().flatten().peekable();
    statements.peek()?;

    Some(format!(
        "tell application \"Things3\"\n  \
           set theArea to area id \"{}\"\n  \
           {}\n\
         end tell",
        escape_applescript(area_id),
        statements.join("\n  ")
    ))
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn open_url_script_leaves_shell_quoting_to_applescript() {
        assert_eq!(
            open_url_script("things:///add?title=Buy%20milk"),
            r#"do shell script "open -g " & quoted form of "things:///add?title=Buy%20milk""#
        );
        // Nothing in a URL can close the string literal it is carried in.
        assert_eq!(
            open_url_script(r#"x"; rm -rf ~; "\"#),
            r#"do shell script "open -g " & quoted form of "x\"; rm -rf ~; \"\\""#
        );
    }

    #[test]
    fn add_area_script_creates_area_and_returns_id() {
        assert_eq!(
            add_area_script("Work"),
            "tell application \"Things3\"\n  \
               set newArea to make new area with properties {name:\"Work\"}\n  \
               return id of newArea\n\
             end tell"
        );
    }

    #[test]
    fn add_area_script_escapes_double_quotes() {
        let script = add_area_script(r#"My "Special" Area"#);

        assert!(
            script.contains(r#"{name:"My \"Special\" Area"}"#),
            "{script}"
        );
    }

    #[test]
    fn add_area_script_escapes_backslashes_before_quotes() {
        let script = add_area_script(r#"back\slash" & do shell script "x"#);

        assert!(
            script.contains(r#"{name:"back\\slash\" & do shell script \"x"}"#),
            "{script}"
        );
    }

    #[test]
    fn update_area_script_renames() {
        assert_eq!(
            update_area_script("area-uuid", Some("New Name"), None).unwrap(),
            "tell application \"Things3\"\n  \
               set theArea to area id \"area-uuid\"\n  \
               set name of theArea to \"New Name\"\n\
             end tell"
        );
    }

    #[test]
    fn update_area_script_sets_tags() {
        let tags = ["work".to_owned(), "urgent".to_owned()];

        let script = update_area_script("area-uuid", None, Some(&tags)).unwrap();

        assert!(script.contains(r#"set tag names of theArea to "work,urgent""#));
        assert!(!script.contains("set name of theArea"));
    }

    #[test]
    fn update_area_script_sets_title_and_tags_together() {
        let tags = ["a".to_owned()];

        let script = update_area_script("area-uuid", Some("Renamed"), Some(&tags)).unwrap();

        assert!(script.contains(
            "  set name of theArea to \"Renamed\"\n  set tag names of theArea to \"a\"\n"
        ));
    }

    #[test]
    fn update_area_script_clears_tags_with_empty_list() {
        let script = update_area_script("area-uuid", None, Some(&[])).unwrap();

        assert!(script.contains(r#"set tag names of theArea to """#));
    }

    #[test]
    fn update_area_script_escapes_every_interpolated_value() {
        let tags = [r#"t"ag"#.to_owned()];

        let script = update_area_script(r#"id"x"#, Some(r#"Na"me"#), Some(&tags)).unwrap();

        assert!(script.contains(r#"area id "id\"x""#));
        assert!(script.contains(r#"to "Na\"me""#));
        assert!(script.contains(r#"to "t\"ag""#));
    }

    #[test]
    fn update_area_script_is_none_when_nothing_changes() {
        assert_eq!(update_area_script("area-uuid", None, None), None);
    }
}
