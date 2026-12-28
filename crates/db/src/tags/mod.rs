//! The tags of a workspace. They are the options of its property with the role `tags`, which is made with the
//! first of them.
//!
//! A tag's name is seen by every member who is not a guest, and by guests on the pages that they can read. So
//! what lists tags for a guest, or for a program that may only go into one space, goes by `readable_cte!`.

mod read;
mod write;

pub(crate) use read::{lists_with_tag, seen_tags};
pub(crate) use write::tag_new_pages;
pub use write::{MOST_TAGS_ON_A_PAGE, ensure_tags};
