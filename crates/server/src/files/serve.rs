//! What a file is sent with.
//!
//! It comes from the address of the application, so whatever a browser would run in it, it would run with the
//! session of whoever looks at it. Therefore:
//!
//! - its type is the one that its bytes have, and a browser may not guess another (`nosniff`, which every
//!   answer has);
//! - only images, sounds and videos are shown. All else is saved, HTML and what is unknown included;
//! - so is an SVG, which is a document that can hold scripts, links and forms. A page shows it as an image
//!   all the same: there none of that works, and `Content-Disposition` is not looked at;
//! - if a browser opens one as a page after all, the policy forbids it to load, to run and to send anything,
//!   and puts it into an origin of its own.

use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use zettel_api::{FileDisposition, FileKind};
use zettel_db::files::{ByteRange, FileOnPage};
use zettel_doc::media::MediaType;

use super::name::content_disposition;
use super::range::Part;
use crate::app_error::AppError;

const POLICY: &str = "default-src 'none'; frame-ancestors 'none'; sandbox";

/// Firefox applies it to an image as well, and many are drawn with styles, fonts and images of their own.
const SVG_POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; \
                          frame-ancestors 'none'; sandbox";

/// Other sites cannot put it on a page of theirs.
const RESOURCE_POLICY: HeaderName = HeaderName::from_static("cross-origin-resource-policy");

/// Whether a browser may open such a file as a page of its own.
fn can_be_shown(media: MediaType) -> bool {
    match media.kind() {
        FileKind::Image => media != MediaType::Svg,
        FileKind::Audio | FileKind::Video => true,
        FileKind::Document => false,
    }
}

/// The beginning of an answer, and which bytes come after it.
#[derive(Debug)]
pub(super) struct Served {
    pub(super) status: StatusCode,
    pub(super) headers: HeaderMap,
    /// `None` if there are none, and nobody needs to be asked for them.
    pub(super) bytes: Option<ByteRange>,
}

/// What to answer to a request with these headers, by somebody who may read the file.
pub(super) fn serve(
    file: &FileOnPage,
    asked: FileDisposition,
    request: &HeaderMap,
) -> Result<Served, AppError> {
    // What is in a file never changes, so its id is enough to name a version. A hash would tell more: whoever
    // sees it in a log could say which file it was.
    let tag = format!("\"{}\"", file.id.0);
    let mut headers = describe(file, asked, &tag)?;
    if has_it_already(request, &tag) {
        return Ok(Served {
            status: StatusCode::NOT_MODIFIED,
            headers,
            bytes: None,
        });
    }
    let whole = ByteRange {
        start: 0,
        end: file.size,
    };
    let size = file.size;
    let (status, bytes, range) = match Part::asked_for(request, &tag, size) {
        Part::Whole => (StatusCode::OK, whole, None),
        Part::Range(part) => {
            let (first, last) = (part.start, part.end.saturating_sub(1));
            let range = format!("bytes {first}-{last}/{size}");
            (StatusCode::PARTIAL_CONTENT, part, Some(range))
        }
        Part::Nothing => {
            let range = header_text(&format!("bytes */{size}"))?;
            return Ok(Served {
                status: StatusCode::RANGE_NOT_SATISFIABLE,
                headers: HeaderMap::from_iter([(header::CONTENT_RANGE, range)]),
                bytes: None,
            });
        }
    };
    if let Some(range) = range {
        headers.insert(header::CONTENT_RANGE, header_text(&range)?);
    }
    headers.insert(header::CONTENT_LENGTH, (bytes.end - bytes.start).into());
    Ok(Served {
        status,
        headers,
        bytes: Some(bytes),
    })
}

fn header_text(text: &str) -> Result<HeaderValue, AppError> {
    HeaderValue::try_from(text).map_err(|error| AppError::Internal(error.into()))
}

fn describe(file: &FileOnPage, asked: FileDisposition, tag: &str) -> Result<HeaderMap, AppError> {
    let shown = match asked {
        FileDisposition::Inline if can_be_shown(file.media) => FileDisposition::Inline,
        FileDisposition::Inline | FileDisposition::Attachment => FileDisposition::Attachment,
    };
    let policy = if file.media == MediaType::Svg {
        SVG_POLICY
    } else {
        POLICY
    };
    let fixed = HeaderValue::from_static;
    let headers = [
        (header::CONTENT_TYPE, fixed(file.media.mime())),
        (
            header::CONTENT_DISPOSITION,
            header_text(&content_disposition(shown, &file.name))?,
        ),
        (header::CONTENT_SECURITY_POLICY, fixed(policy)),
        (RESOURCE_POLICY, fixed("same-origin")),
        // A browser may keep it, and asks each time whether whoever looks at it may still do so.
        (header::CACHE_CONTROL, fixed("private, no-cache")),
        (header::ETAG, header_text(tag)?),
        (header::ACCEPT_RANGES, fixed("bytes")),
    ];
    Ok(headers.into_iter().collect())
}

/// Whether the client has this version of the file, as `If-None-Match` says.
fn has_it_already(request: &HeaderMap, tag: &str) -> bool {
    let lists = request.get_all(header::IF_NONE_MATCH).iter();
    let mut tags = lists
        .filter_map(|list| list.to_str().ok())
        .flat_map(|list| list.split(','));
    // A `,` cannot be in one of ours.
    tags.any(|other| {
        let other = other.trim();
        other == "*" || other.strip_prefix("W/").unwrap_or(other) == tag
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_tags_is_looked_through() {
        for (lists, expected) in [
            (vec!["\"a\""], true),
            (vec!["W/\"a\""], true),
            (vec!["\"b\", \"a\""], true),
            (vec!["\"b\"", "\"a\""], true),
            (vec!["*"], true),
            (vec!["\"b\""], false),
            (vec!["a"], false),
            (vec![""], false),
            (vec![], false),
        ] {
            let lists_of = lists
                .iter()
                .map(|list| (header::IF_NONE_MATCH, list.parse().unwrap()));
            let mut request = HeaderMap::new();
            for (name, value) in lists_of {
                request.append(name, value);
            }
            assert_eq!(has_it_already(&request, "\"a\""), expected, "{lists:?}");
        }
    }

    #[test]
    fn nothing_that_a_browser_runs_is_shown() {
        for (head, expected) in [
            (b"\x89PNG\r\n\x1a\n".as_slice(), true),
            (b"GIF89a", true),
            (b"ID3", true),
            (b"\x1a\x45\xdf\xa3\x42\x82\x84webm", true),
            (b"<svg xmlns='http://www.w3.org/2000/svg'>", false),
            (b"%PDF-1.7", false),
            (b"PK\x03\x04", false),
            (b"<!DOCTYPE html><script>", false),
            (b"alert(1)", false),
        ] {
            assert_eq!(
                can_be_shown(zettel_doc::media::sniff(head)),
                expected,
                "{head:?}"
            );
        }
    }
}
