//! Comments on pages: threads about a page, and what people say in them.
//!
//! Whoever can open a page reads its comments ([`TO_READ_COMMENTS`]), and a visitor with a public link never
//! does: nothing here takes anything but a [`Scope`](crate::Scope), which a visitor has none of. Stored are ids
//! and words. What somebody is called, and the title of a page that a comment links to, are looked up for each
//! reader as they may know them then.

mod gone;
mod imported;
mod inspect;
mod place;
mod read;
mod rows;
mod standing;
mod told;
mod under_way;
mod write;

pub use gone::{LeftInText, MarkLeft};
pub(crate) use imported::put_imported_threads;
pub use imported::{ImportedComment, ImportedThread, ResolvedBy};
pub use inspect::{CommentDamage, DamagedComment, InspectedComments};
pub use place::PlacedThread;
pub(crate) use place::{confirm_marks, confirmed};
pub use read::{TO_READ_COMMENTS, ThreadPart};
pub(crate) use read::{
    comment_of, not_there, readable_comments, readable_threads, said_columns, said_in, there,
    thread_by_page, threads_on_readable, writers_before,
};
pub(crate) use rows::{SaidRow, Stored, author, plain_text, shown};
pub(crate) use standing::{Standing, store_standing};
pub(crate) use under_way::{Confirmed, Placings};
