//! The files of a page.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::body::left_out;
use crate::lists::a_few;
use crate::newtypes::{is_forbidden, is_invisible};
use crate::text::wire_text;
use crate::{FileId, PageId, WebLink};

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

impl FileName {
    /// The name that comes closest to `raw`, which may be from another program. One that is too long is cut in
    /// front of what looks like its extension. `None` if nothing of it shows.
    #[must_use]
    pub fn nearest(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        if raw.chars().count() <= Self::MAX_CHARS {
            return Self::try_from(raw.to_owned()).ok();
        }
        let extension = raw.rsplit_once('.').map_or("", |(_, extension)| extension);
        let is_one = extension.len() <= 10 && extension.bytes().all(|b| b.is_ascii_alphanumeric());
        let end = if is_one && !extension.is_empty() {
            format!(".{extension}")
        } else {
            String::new()
        };
        let kept = raw.chars().take(Self::MAX_CHARS - end.len());
        Self::try_from(kept.collect::<String>().trim_end().to_owned() + &end).ok()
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

/// A file that was put on a page just now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct UploadedFile {
    pub id: FileId,
    pub name: FileName,
    pub kind: FileKind,
    pub size_bytes: u32,
    /// The line of Markdown that shows it, for the text of its page: `![name](zettel:file/<id>)` for an image, and
    /// `[name](zettel:file/<id>)` for any other file.
    pub markdown: String,
}

impl UploadedFile {
    #[must_use]
    pub fn new(file: StoredFile, markdown: String) -> Self {
        let StoredFile {
            id,
            name,
            kind,
            size_bytes,
        } = file;
        Self {
            id,
            name,
            kind,
            size_bytes,
            markdown,
        }
    }
}

/// Whether a page shows a file that is put on it, as its last block. If not, a block has to name the file first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ShowFile(pub bool);

/// Has the server fetch a file from the web and put it on a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct FetchFile {
    /// The address of the file itself, not of a page that shows it.
    pub url: WebLink,
    /// What the file is called. Left out, it is what the other server says, or else the end of the address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub name: Option<FileName>,
    /// Left out, the page does not show the file yet.
    #[serde(default, deserialize_with = "left_out")]
    pub show: ShowFile,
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
    #[serde(deserialize_with = "some_files")]
    pub file_ids: Vec<FileId>,
}

impl CopyFiles {
    /// How many files one request copies.
    pub const MAX_FILES: usize = 100;
}

fn some_files<'de, D: Deserializer<'de>>(json: D) -> Result<Vec<FileId>, D::Error> {
    a_few(json, 1..=CopyFiles::MAX_FILES, "files at a time")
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
    UploadedFile::export_all(config)?;
    ShowFile::export_all(config)?;
    FetchFile::export_all(config)?;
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
    fn any_text_that_shows_gives_a_name() {
        for (raw, expected) in [
            (" plan.pdf ", Some("plan.pdf".to_owned())),
            ("a/b", Some("a_b".to_owned())),
            (" ", None),
            ("..", None),
            (
                &format!("{}.jpeg", "é".repeat(300)),
                Some("é".repeat(250) + ".jpeg"),
            ),
            (&"x".repeat(300), Some("x".repeat(255))),
            (
                &format!("x.{}", "y".repeat(300)),
                Some("x.".to_owned() + &"y".repeat(253)),
            ),
        ] {
            let name = FileName::nearest(raw).map(String::from);
            assert_eq!(name, expected, "{raw}");
        }
    }

    #[test]
    fn a_file_from_the_web_needs_only_its_address() {
        let read = |json: serde_json::Value| serde_json::from_value::<FetchFile>(json).ok();
        let least = read(json!({ "url": "https://example.org/a.png" })).unwrap();
        assert_eq!((&least.name, least.show), (&None, ShowFile(false)));
        let null = read(json!({ "url": "https://example.org/a.png", "name": null, "show": null }));
        assert_eq!(null.as_ref(), Some(&least));
        let named = json!({ "url": "http://example.org/", "name": " a/b.txt ", "show": true });
        let named = read(named).unwrap();
        assert_eq!(named.name.as_ref().map(FileName::as_str), Some("a_b.txt"));
        assert_eq!(named.show, ShowFile(true));
        for wrong in [
            json!({}),
            json!({ "url": "" }),
            json!({ "url": "example.org/a.png" }),
            json!({ "url": "zettel:file/x" }),
            json!({ "url": "file:///etc/passwd" }),
            json!({ "url": "https://example.org/", "name": ".." }),
        ] {
            assert_eq!(read(wrong.clone()), None, "{wrong}");
        }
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
