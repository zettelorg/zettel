//! What pages mean: the numbers that a model of the server has made of them. See `zettel-meaning` for what they are.
//!
//! They are made of a page as an index of words is, in the background and by nobody's request: the server asks which pages no
//! model has read as they are now, reads one, and stores what came of it. What is stored with it is the version of the page
//! that was read, so whatever is left undone by a server that was killed is found by the next one.
//!
//! **Nothing here knows who may read a page.** Whoever compares these numbers with a question asks for those of pages that its
//! reader can open, and that is one place: `ReadableView::nearest` in `zettel-index`.

mod inspect;
mod read;
mod stored;
mod walk;

pub use inspect::InspectedMeanings;
pub use read::PageToRead;
pub use stored::{Meanings, NewMeaning, StoredMeaning};
