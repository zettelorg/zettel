//! What is written where: the result, and nothing else, on standard output; everything else on standard
//! error. All of it goes through [`Clean`].

use std::io::{self, IsTerminal as _, Write as _};

use clap::ArgMatches;

use crate::problem::Problem;
use crate::profile::setting;
use crate::table;
use crate::text::Clean;
use crate::value::Json;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Form {
    /// For people. It may change with any release.
    Text,
    /// What the server sent, one document on a line.
    Json,
}

impl Form {
    pub(crate) fn chosen(flags: &ArgMatches) -> Result<Self, Problem> {
        match setting(flags, "output", "ZTL_OUTPUT")?.as_deref() {
            None | Some("text") => Ok(Self::Text),
            Some("json") => Ok(Self::Json),
            Some(other) => Err(Problem::Usage(format!(
                "ZTL_OUTPUT is text or json, not {other:?}"
            ))),
        }
    }

    /// Writes the JSON of an answer as the result.
    pub(crate) fn answer(self, json: &str) -> Result<(), Problem> {
        match (self, serde_json::from_str::<Json>(json)) {
            (Self::Text, Ok(value)) => self::text(&value),
            // Too deep to be read as a table.
            (Self::Text, Err(_)) | (Self::Json, _) => {
                result(&format!("{}\n", Clean::json(json).as_str()))
            }
        }
    }
}

/// Writes a value for people as the result.
pub(crate) fn text(value: &Json) -> Result<(), Problem> {
    if *value == Json::List(Vec::new()) {
        note("There is nothing in this list.");
    }
    lines(&table::shown(value))
}

/// Writes text as the result.
pub(crate) fn lines(text: &str) -> Result<(), Problem> {
    result(Clean::lines(text).as_str())
}

fn result(clean: &str) -> Result<(), Problem> {
    bytes(clean.as_bytes())
}

/// Writes bytes as the result, as they are.
fn bytes(bytes: &[u8]) -> Result<(), Problem> {
    let mut stdout = io::stdout().lock();
    let written = stdout.write_all(bytes).and_then(|()| stdout.flush());
    written.map_err(Problem::here("cannot write the result"))
}

/// Writes a file from the server as the result. A terminal would obey what is in it.
pub(crate) fn file(content: &[u8]) -> Result<(), Problem> {
    if io::stdout().is_terminal() {
        return Err(Problem::Other(format!(
            "this is a file of {} bytes and not text: send it somewhere with > FILE",
            content.len()
        )));
    }
    bytes(content)
}

/// Tells the person something that is not the result.
pub(crate) fn note(text: &str) {
    let line = format!("{}\n", Clean::line(text).without_tokens().as_str());
    // There is nobody left to tell if this fails.
    let _ = io::stderr().write_all(line.as_bytes());
}

/// The same for somebody who sits there and waits. Whoever reads standard error later has no use for it.
pub(crate) fn remark(text: &str) {
    if io::stderr().is_terminal() {
        note(text);
    }
}

/// The same with line breaks.
pub(crate) fn notes(text: &str) {
    let _ = io::stderr().write_all(Clean::lines(text).without_tokens().as_str().as_bytes());
}

/// The same for JSON, one line.
pub(crate) fn note_json(json: &str) {
    let line = format!("{}\n", Clean::json(json).without_tokens().as_str());
    let _ = io::stderr().write_all(line.as_bytes());
}
