//! Lines of text in their one form. The rules are with the types of a line, in `zettel-api`, which reads what a
//! comment says by them: here they are for the text of a page.

pub use zettel_api::line::canonical_line;
pub(crate) use zettel_api::line::{Line, canonical_marks, clean, single_line};
