//! Search by meaning, without the model: a page is cut into pieces, a model (`zettel-embed`) turns each piece into
//! numbers that stand for what it says, and what somebody looks for is compared with those.
//!
//! | Need                                              | Entry point                         |
//! | ------------------------------------------------- | ----------------------------------- |
//! | the pieces of a page                              | [`cut()`]                           |
//! | the pieces of a comment, which are its own        | [`cut_comment`]                     |
//! | all that is read of a page, and no more           | [`cut_page`]                        |
//! | whether a piece says what it said before          | [`Piece::hash`]                     |
//! | the numbers of a piece, and of what is looked for | [`PassageVector`], [`QueryVector`]  |
//! | how near the two are                              | [`QueryVector::cosine`]             |
//! | what is stored of a page                          | [`Passages`]                        |
//! | whether it was made as it would be now            | [`MadeBy`]                          |
//!
//! # Pieces
//!
//! A piece is paragraphs up to about 900 characters, with the title of the page and the heading above them in front.
//! Each heading begins a new piece, so an edit changes the pieces from there to the next heading and no others, and
//! only those are computed again. No text is left out but white space at the ends of lines and of cuts.
//!
//! What a comment says is never in a piece of the text, because some readers get no comments. The two are types of their
//! own ([`OfText`], [`OfComments`]) until they are in the database, and there each says of itself what it is.
//!
//! How much a model reads at once is counted in its own words, which are not known here. So the length of a piece is an
//! estimate, and [`Said::divided`] is for whoever hears from the model that it was too long. **Nothing is ever read in part.**
//!
//! # Numbers
//!
//! The numbers of a text say much of what is in it. They need the same protection as the text, and `Debug` does not
//! show them. A vector is a direction and has no length that means something, so its numbers are stored as one byte
//! each, the largest as 127.
//!
//! Numbers of two models say nothing about each other. So what was stored is only read by whoever says what it was made by
//! and what makes it now ([`Stored::read`]).
//!
//! Nothing here knows who may read a page.

mod cut;
mod made_by;
mod page;
mod passages;
mod piece;
mod split;
mod vector;

pub use cut::{cut, cut_comment};
pub use made_by::MadeBy;
pub use page::{CutPage, CutPiece, MOST_CHARACTERS, MOST_PIECES, PagePassages, cut_page};
pub use passages::{Damaged, Passage, Passages, Stored};
pub use piece::{Kind, OfComments, OfText, Piece, PieceHash, Said};
pub use vector::{NUMBERS, NoDirection, PassageVector, QueryVector};

/// The version of how a page is cut.
///
/// **Bump this in every change that alters what [`cut()`] or [`cut_comment`] gives for any input**, also when it comes
/// from `unicode-segmentation`. It is part of [`MadeBy`], so whatever was made by another version is made again.
/// `tests/meaning/golden.rs` fails until it is bumped.
pub const CUT_VERSION: u16 = 1;
