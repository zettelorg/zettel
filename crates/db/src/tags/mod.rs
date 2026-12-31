//! The tags of a workspace. They are the options of its property with the role `tags`, which is made with the
//! first of them.
//!
//! A tag's name is seen by every member who is not a guest, and by guests on the pages that they can read. So
//! what lists tags for a guest, or for a program that may only go into one space, goes by `readable_cte!`.

mod by_name;
mod read;
mod several;
mod write;

pub(crate) use by_name::{NamesOfTags, TagsBefore, known_tags, tags_to_find};
pub(crate) use read::{seen_tags, with_tag};
pub(crate) use several::put_on_a_new_page;
pub use write::ensure_tags;
pub(crate) use write::{color_of, ensure_colored_tags, make_property, put_tags};
