//! Finding a place on a page by the words that are there, as somebody names them who has read the page.
//!
//! | Need                                       | Entry point                           |
//! | ------------------------------------------ | ------------------------------------- |
//! | the words that a comment is to be about    | [`quoted()`]                          |
//! | the end of what stands under a heading     | [`section()`]                         |
//! | a heading and what stands under it         | [`under()`], and [`headings()`] for all |
//! | new text without the title in front of it  | [`without_title()`]                   |
//! | pieces of the Markdown of a page           | [`rewrite()`](crate::markdown::rewrite()) |
//!
//! # Leniently
//!
//! A program that repeats what it has read changes small things in it without meaning to. So words that are
//! nowhere as they were written are looked for once more, and then these count as the same:
//!
//! - a character with a backslash before it, or written as HTML writes it (`&lt;`, `&#32;`), and the bare one;
//! - white space of any kind and length between two words, a single end of a line among it. An empty line is more
//!   than that: it stands between two blocks;
//! - curly and straight quotes, hyphens and dashes of every length, `…` and three dots;
//! - characters that show nothing, such as a soft hyphen, and the one that makes a sign colourful.
//!
//! Letters are never guessed, and neither is their case. There is one such comparison, for all of the above.
//!
//! **A place that is found so is taken only if it is the only one.** Words that are in several places, or in
//! none, are a [`NotOne`], which quotes what is on the page.
//!
//! That is enough for whoever only points at words, such as for a comment. Where something is changed, it is not:
//! [`rewrite()`](crate::markdown::rewrite()) takes such a place only if what was named means the same there to
//! whoever reads Markdown, and quotes the page otherwise. White space at the ends of what was named has to be there
//! to the letter.

mod excerpt;
mod fold;
mod quoted;
mod search;
mod section;
mod shown;
mod title;

pub(crate) use fold::{Layers, character, split_ends};
pub(crate) use search::{Places, Searched};

pub use excerpt::{Excerpt, Written};
pub use quoted::{QuoteError, quoted};
pub use search::{Likeness, NotOne};
pub use section::{
    HeadingError, HeadingLine, Headings, MOST_HEADINGS, Section, Stretch, headings, section, under,
};
pub use title::without_title;
