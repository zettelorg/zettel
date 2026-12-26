//! The files of a page.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::newtypes::{is_forbidden, is_invisible};
use crate::text::wire_text;
use crate::{FileId, PageId};

wire_text! {
    /// What a file is called: a single line without `/` and `\`, which become `_`, as do control
    /// characters and those that change the direction of the text.
    #[derive(Debug)]
    FileName {
        what: "file name",
        rule: "characters that show, and neither `.` nor `..`",
        format: "file-name",
        chars: 1..=255,
        normalize: |raw| {
            let is_odd = |c| is_forbidden(c) || matches!(c, '/' | '\\');
            raw.trim().replace(is_odd, "_")
        },
        accept: |name| {
            name.chars().any(|c| !is_invisible(c)) && !matches!(name, "." | "..")
        },
        read: as_str,
        typescript: (type = "string"),
    }
}

/// How the UI shows a file. The server finds out by looking into it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    Image,
    Audio,
    Video,
    Document,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct StoredFile {
    pub id: FileId,
    pub name: FileName,
    pub kind: FileKind,
    pub size_bytes: u32,
}

/// Up to 500 files of a page, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct FileList {
    pub files: Vec<StoredFile>,
    /// The last id of this part, to ask for the next one with; `null` on the last part.
    pub next: Option<FileId>,
}

/// Files of another page to put on this one as well.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct CopyFiles {
    pub from_page_id: PageId,
    /// 1 to 100.
    #[serde(deserialize_with = "a_few")]
    pub file_ids: Vec<FileId>,
}

impl CopyFiles {
    /// How many files one request copies.
    pub const MAX_FILES: usize = 100;
}

fn a_few<'de, D: Deserializer<'de>>(json: D) -> Result<Vec<FileId>, D::Error> {
    let ids = Vec::deserialize(json)?;
    if (1..=CopyFiles::MAX_FILES).contains(&ids.len()) {
        Ok(ids)
    } else {
        let message = format!("copy 1 to {} files at a time", CopyFiles::MAX_FILES);
        Err(serde::de::Error::custom(message))
    }
}

/// A file that was copied, and what it is on the page it was copied to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct CopiedFile {
    pub from: FileId,
    pub file: StoredFile,
}

/// What a browser does with a file.
///
/// - `inline`: shows it, if it is an image, a sound or a video.
/// - `attachment`: saves it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum FileDisposition {
    Inline,
    Attachment,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    FileName::export_all(config)?;
    StoredFile::export_all(config)?;
    FileList::export_all(config)?;
    CopyFiles::export_all(config)?;
    CopiedFile::export_all(config)?;
    FileDisposition::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn name(raw: &str) -> Option<String> {
        FileName::try_from(raw.to_owned()).ok().map(String::from)
    }

    #[test]
    fn a_name_can_be_shown_and_stored_everywhere() {
        for (raw, expected) in [
            (" report.pdf ", Some("report.pdf")),
            ("Übersicht 2026.xlsx", Some("Übersicht 2026.xlsx")),
            ("../../etc/passwd", Some(".._.._etc_passwd")),
            ("C:\\plan.txt", Some("C:_plan.txt")),
            ("a\0b\nc", Some("a_b_c")),
            ("gpj.\u{202e}exe", Some("gpj._exe")),
            ("...", Some("...")),
            (".", None),
            ("..", None),
            ("", None),
            (" \t", None),
            ("\u{200b}", None),
        ] {
            assert_eq!(name(raw).as_deref(), expected, "{raw:?}");
        }
        assert!(name(&"é".repeat(255)).is_some());
        assert!(name(&"é".repeat(256)).is_none());
    }

    #[test]
    fn a_bounded_number_of_files_is_copied_at_once() {
        for (count, is_fine) in [(0, false), (1, true), (100, true), (101, false)] {
            let ids = vec![FileId::generate(); count];
            let copy = json!({ "from_page_id": PageId::generate(), "file_ids": ids });
            let read = serde_json::from_value::<CopyFiles>(copy);
            assert_eq!(read.is_ok(), is_fine, "{count}");
        }
    }
}
