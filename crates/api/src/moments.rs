//! Places in lists of pages that go by the time at which something happened to them, newest first.

use time::OffsetDateTime;
use uuid::Uuid;

use crate::{PageId, Timestamp};

/// Declares the place where such a list goes on. It holds the time as well as the page, so it still works when that
/// page has left the list.
///
/// ```ignore
/// moment_cursor! {
///     /// A place in the trash.
///     TrashCursor, "trash-cursor";
///     #[error("a place in the trash must be the `next` of a part of it")]
///     TrashCursorError
/// }
/// ```
macro_rules! moment_cursor {
    ($(#[$meta:meta])* $name:ident, $format:tt; $(#[$why:meta])* $error:ident) => {
        $(#[$meta])*
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq,
            serde::Serialize, serde::Deserialize, utoipa::ToSchema, ts_rs::TS,
        )]
        #[serde(try_from = "String", into = "String")]
        #[schema(value_type = String, format = $format)]
        #[ts(as = "<Self as crate::newtypes::Branded>::Brand")]
        pub struct $name(($crate::Timestamp, $crate::PageId));

        $crate::newtypes::branded!($name);

        impl $name {
            /// After the page `page_id`, to which it happened at `at`.
            #[must_use]
            pub fn after(at: $crate::Timestamp, page_id: $crate::PageId) -> Self {
                Self((at, page_id))
            }

            #[must_use]
            pub fn at(self) -> $crate::Timestamp {
                self.0.0
            }

            #[must_use]
            pub fn page_id(self) -> $crate::PageId {
                self.0.1
            }
        }

        /// Why text is no place in this list.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
        $(#[$why])*
        pub struct $error;

        impl From<$name> for String {
            fn from($name((at, page_id)): $name) -> Self {
                $crate::moments::written(at, page_id)
            }
        }

        impl TryFrom<String> for $name {
            type Error = $error;

            fn try_from(text: String) -> Result<Self, $error> {
                $crate::moments::read(&text).map(Self).ok_or($error)
            }
        }
    };
}

pub(crate) use moment_cursor;

/// The time in microseconds, which is all that Postgres stores, and the page.
pub(crate) fn written(at: Timestamp, page_id: PageId) -> String {
    let micros = OffsetDateTime::from(at).unix_timestamp_nanos() / 1000;
    format!("{micros}_{}", page_id.0)
}

pub(crate) fn read(text: &str) -> Option<(Timestamp, PageId)> {
    let (micros, page) = text.split_once('_')?;
    let nanos = i128::from(micros.parse::<i64>().ok()?) * 1000;
    let at = OffsetDateTime::from_unix_timestamp_nanos(nanos).ok()?;
    let (at, page_id) = (at.into(), PageId(Uuid::try_parse(page).ok()?));
    // One place is written in one way.
    (written(at, page_id) == text).then_some((at, page_id))
}
