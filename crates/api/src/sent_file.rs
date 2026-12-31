//! Files that come in a request: by their address on the web, which the server fetches, or as they are.
//!
//! [`SentFile`] is how the requests say it that bring files along with a text ([`WriteMarkdown`](crate::WriteMarkdown),
//! [`NewPage`](crate::NewPage)). [`NewFile`] is what the server does, and only the `TryFrom` here makes one of the other.
//! That a file comes in one of the two ways is said once, by [`FileSource::read`], which the tool that uploads a file asks too.

use std::fmt;

use base64::Engine as _;
use base64::alphabet;
use base64::engine::DecodePaddingMode;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig};
use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::lists::up_to;
use crate::{FileName, WebLink, WrongBody, WrongField};

/// Programs leave the signs at the end out as they like.
const BASE64: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// The bytes of a file, as base64.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(try_from = "String", into = "String")]
#[schema(value_type = String, max_length = 955_736, format = "base64")]
#[ts(type = "string")]
pub struct FileContent(Vec<u8>);

/// Why a text is no [`FileContent`]. It does not repeat the text, which is long.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FileContentError {
    #[error("this is not the base64 of a file, without anything before it: {0}")]
    NotBase64(base64::DecodeError),
    #[error(
        "a file in a request has at most {} KiB: name its address as `url`, or upload it by itself",
        FileContent::MAX_BYTES >> 10
    )]
    TooLarge,
}

impl FileContent {
    /// The largest file. A message of an AI client has to have room for it, and a model writes every character of it.
    pub const MAX_BYTES: usize = 700 << 10;

    /// The same as base64.
    pub const MAX_CHARS: usize = Self::MAX_BYTES.div_ceil(3) * 4;

    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

impl TryFrom<Vec<u8>> for FileContent {
    type Error = FileContentError;

    fn try_from(bytes: Vec<u8>) -> Result<Self, FileContentError> {
        if bytes.len() > Self::MAX_BYTES {
            return Err(FileContentError::TooLarge);
        }
        Ok(Self(bytes))
    }
}

/// Base64 is often broken into lines.
impl TryFrom<String> for FileContent {
    type Error = FileContentError;

    fn try_from(mut text: String) -> Result<Self, FileContentError> {
        text.retain(|c| !c.is_ascii_whitespace());
        let bytes = BASE64.decode(text).map_err(FileContentError::NotBase64)?;
        Self::try_from(bytes)
    }
}

impl From<FileContent> for String {
    fn from(content: FileContent) -> Self {
        BASE64.encode(content.0)
    }
}

/// The bytes are for no log.
impl fmt::Debug for FileContent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FileContent({} bytes)", self.0.len())
    }
}

/// A file that comes with a text. Say `url` or `content`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, TS)]
pub struct SentFile {
    /// The server fetches it from there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub url: Option<WebLink>,
    /// Up to 700 KiB of it, which count towards the size of the request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub content: Option<FileContent>,
    /// What it is called. Needed with `content`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub name: Option<FileName>,
}

impl SentFile {
    /// How many come with one text.
    pub const MAX_FILES: usize = 10;
}

/// Reads the files that come with a text, if there are any.
pub(crate) fn sent_files<'de, D: Deserializer<'de>>(json: D) -> Result<Vec<SentFile>, D::Error> {
    up_to(json, SentFile::MAX_FILES, "files with one text")
}

/// The one place where the bytes of a file are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileSource {
    Web(WebLink),
    Content(FileContent),
}

impl FileSource {
    /// What the two fields mean that every request with a file has.
    ///
    /// # Errors
    ///
    /// Unless there is one of them.
    pub fn read(url: Option<WebLink>, content: Option<FileContent>) -> Result<Self, WrongField> {
        match (url, content) {
            (Some(url), None) => Ok(Self::Web(url)),
            (None, Some(content)) => Ok(Self::Content(content)),
            (None, None) => Err(WrongField {
                field: "url",
                message: "say which file: `url` with its address on the web, or `content` with the file as base64",
            }),
            (Some(_), Some(_)) => Err(WrongField {
                field: "content",
                message: "`url` and `content` are two files: leave one of them out here, and send it by itself",
            }),
        }
    }
}

/// A file to put on a page. See [`SentFile`], which is how a request says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewFile {
    Web {
        url: WebLink,
        /// `None`: what its server says, or else the end of the address.
        name: Option<FileName>,
    },
    /// Nothing but its sender says what it is called.
    Content {
        content: FileContent,
        name: FileName,
    },
}

impl TryFrom<SentFile> for NewFile {
    type Error = WrongField;

    fn try_from(SentFile { url, content, name }: SentFile) -> Result<Self, WrongField> {
        match FileSource::read(url, content)? {
            FileSource::Web(url) => Ok(Self::Web { url, name }),
            FileSource::Content(content) => {
                let name = name.ok_or(WrongField {
                    field: "name",
                    message: "say what the file is called as `name`: `content` alone does not say it",
                })?;
                Ok(Self::Content { content, name })
            }
        }
    }
}

/// What a request asks for, with the files that came along. Its text shows one as `![words](file:0)` or `[words](file:0)`, by
/// its place among them.
///
/// A request that can bring files becomes one of these and nothing else, so nobody makes the change and forgets the files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AndFiles<T> {
    pub change: T,
    /// [`SentFile::MAX_FILES`] at most.
    pub files: Vec<NewFile>,
}

impl<T> AndFiles<T> {
    pub(crate) fn of(change: T, sent: Vec<SentFile>) -> Result<Self, WrongBody> {
        let read = |(number, file)| {
            NewFile::try_from(file).map_err(|wrong| WrongBody::Item {
                list: "files",
                number,
                wrong,
            })
        };
        let files = sent.into_iter().enumerate().map(read);
        Ok(Self {
            change,
            files: files.collect::<Result<_, _>>()?,
        })
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    SentFile::export_all(config)
}

#[cfg(test)]
#[path = "sent_file_tests.rs"]
mod tests;
