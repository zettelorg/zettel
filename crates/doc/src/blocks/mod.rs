//! The blocks of a page, and the only code that knows how they are kept in its document.
//!
//! | Need                                       | Entry point                           |
//! | ------------------------------------------ | ------------------------------------- |
//! | the blocks of a document                   | [`read()`]                            |
//! | nodes to insert                            | [`write()`]                           |
//! | the first snapshot of a new document       | [`seed()`], [`seed_with_threads()`], [`seed_again()`] |
//! | the changes that make a page as wanted     | [`replace()`]                         |
//! | the text of a page, for search             | [`SearchText`]                        |
//! | the pages, files and people a page names   | [`links()`]                           |
//! | the texts in a block, to change them       | [`lines_mut()`]                       |
//! | a line that is one link, and as what shown | [`OneLink`], [`ShownAs`]              |
//! | the numbers of the items of lists          | [`ListNumbers`]                       |
//! | a block that this version can write        | [`known()`]                           |
//! | the content of a copy of a page            | [`copy_of()`]                         |
//! | what is different in two versions          | [`compare()`]                         |
//! | an older version, for the page to have it  | [`bring_back()`]                      |
//! | the mark of a comment thread on its words  | [`comment_mark()`], [`COMMENT_RANGE`] |
//! | a range of text as a thread names it       | [`thread_target()`]                   |
//! | the words that each thread is about        | [`marked()`]                          |
//! | the mentions of people, by their ids       | [`mentioned()`]                       |
//! | the threads that a write may name          | [`KnownThreads`]                      |
//! | how long the text is, for a person         | [`count_letters()`]                   |
//! | how much memory blocks take                | [`held()`]                            |
//! | how much a page takes that has them        | [`weigh()`], [`weigh_json()`]         |
//!
//! ```
//! use zettel_api::{Block, BlockContent, Inline};
//! use zettel_doc::blocks::{read, seed};
//! use zettel_doc::engine::{ClientId, DocEngine, OctoEngine, Stored};
//! use zettel_doc::schema::engine_config;
//!
//! let hello = Inline::Text { text: "Hello".to_owned(), marks: Vec::new() };
//! let block = Block::new(BlockContent::Paragraph { text: vec![hello] });
//! let snapshot = seed(std::slice::from_ref(&block))?;
//!
//! let stored = Stored { snapshot: Some(snapshot.as_bytes()), log: Vec::new() };
//! let page = OctoEngine::load(ClientId::random(), &stored, engine_config())?;
//! let blocks = read(&page.tree()?);
//! assert_eq!(blocks.first().map(|block| &block.content), Some(&block.content));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # One form
//!
//! The same page could be written down as blocks in several ways. [`read()`] always gives one of
//! them, and whatever is written is brought into it first:
//!
//! - A block is at most one level deeper than the block above it. A merge can leave a larger
//!   `indent` in a document. It is lowered when it is read, as in the editor, and not repaired in
//!   the document: two servers or browsers that did would work against each other.
//! - Neighbouring pieces of text with the same marks are one piece, and none is empty. Marks are in
//!   the order of [`Mark`](zettel_api::Mark), each once.
//! - A line break inside a line of text is an [`Inline::LineBreak`](zettel_api::Inline::LineBreak),
//!   never a character. Lines in code end with `\n`. The description of an image and the name of a
//!   file are one line.
//! - There is no NUL character, which Postgres cannot store.
//! - An id is used once. The second block with it gets a new one.

mod align;
mod bring_back;
mod change_line;
mod change_table;
mod comment;
mod compare;
mod copy;
mod difference;
mod letters;
mod likeness;
mod line;
mod lines;
mod links;
mod marked;
mod mentioned;
mod numbers;
mod one_link;
mod outline;
mod people;
mod read;
mod replace;
mod seed;
mod sequence;
mod size;
mod text;
mod text_parts;
mod unknown;
mod visible;
mod weight;
mod write;

pub(crate) use difference::{Gap, Unit, difference};
pub(crate) use likeness::{RowTraits, Traits};
pub(crate) use line::{Line, canonical_marks, clean, single_line};
pub(crate) use lines::lines;

pub(crate) use outline::canonical;
pub(crate) use read::{inline, placed};
pub(crate) use sequence::{Pair, best_pairs, between, common_sequence};

pub use bring_back::bring_back;
pub use comment::{COMMENT_RANGE, comment_mark, thread_target};
pub use compare::compare;
pub use copy::{Copies, copy_of, view_in};
pub use letters::count_letters;
pub use line::canonical_line;
pub use lines::lines_mut;
pub use links::{Links, links};
pub use marked::{MarkedWords, marked};
pub use mentioned::{Mentioned, mentioned};
pub use numbers::{ListNumber, ListNumbers, ListPlace};
pub use one_link::{OneLink, ShownAs};
pub use people::{SOMEBODY, without_people};
pub use read::read;
pub use replace::{put_back_among, replace, replace_among};
pub use seed::{SeedError, known, seed, seed_again, seed_with_threads};
pub use size::held;
pub use text::{SearchText, plain, whole_formulas};
pub use weight::{weigh, weigh_json};
pub use write::{KnownThreads, WriteError, check_new, check_new_among, write, write_inside};
