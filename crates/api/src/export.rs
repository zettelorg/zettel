//! Pages as files, for people and for other programs.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::Timestamp;
use crate::words::words;

/// What the pages of an export are written as. The archive has the files that Zettel reads back with either.
///
/// - `markdown`: for other programs, and for people who edit.
/// - `html`: to read in a browser, without any program.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    #[default]
    Markdown,
    Html,
}
words!(ExportFormat {
    Markdown = "markdown",
    Html = "html",
});

impl ExportFormat {
    /// What the name of a page ends with.
    #[must_use]
    pub const fn ending(self) -> &'static str {
        match self {
            Self::Markdown => ".md",
            Self::Html => ".html",
        }
    }
}

/// What became of the last export that somebody began in a workspace, as far as the server knows: it forgets it when it
/// starts anew.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LastExport {
    Never,
    Running {
        began_at: Timestamp,
    },
    /// All of it was sent.
    Whole {
        began_at: Timestamp,
        ended_at: Timestamp,
    },
    /// What arrived is no archive, and no program opens it.
    BrokeOff {
        began_at: Timestamp,
        ended_at: Timestamp,
        why: ExportEnd,
    },
}

/// Why an export ended before its end.
///
/// - `not_taken`: the connection was closed from the other side, or took less than 16 KiB a second.
/// - `took_too_long`: an export may take twelve hours.
/// - `not_allowed`: who began it may not read any more what was left of it, or has another role now.
/// - `not_enough_memory`: it had more files than there was memory for, beside the other exports.
/// - `server_stopped`.
/// - `server_fault`: something is wrong on the server, and its log says what.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum ExportEnd {
    NotTaken,
    TookTooLong,
    NotAllowed,
    NotEnoughMemory,
    ServerStopped,
    ServerFault,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    LastExport::export_all(config)?;
    ExportFormat::export_all(config)
}
