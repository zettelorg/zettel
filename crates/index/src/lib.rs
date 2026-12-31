//! The search index of a workspace, and finding pages in it as one person may see it.
//!
//! | Step                                                | Entry point                 |
//! | --------------------------------------------------- | --------------------------- |
//! | is there an index, and is it whole                  | [`Index::open`]             |
//! | a new one                                           | [`Index::create`]           |
//! | adding, replacing and removing pages                | [`Index::writer`]           |
//! | which state of each page it has                     | [`Index::stored`]           |
//! | what somebody may see of it                         | [`Index::view`]             |
//! | searching for a text                                | [`ReadableView::search`]    |
//! | the best pages for it, asking whoever knows them    | [`ranked`]                  |
//! | pages by date                                       | [`ReadableView::by_date`]   |
//! | pages that say what is meant                        | [`ReadableView::nearest`]   |
//!
//! # Who may see what
//!
//! A person's search depends on the pages that this person can read, and on no others: not a score, not an
//! order, not a cut to the best so many, not another spelling that is offered. So whoever searches asks a
//! [`ReadableView`], and there is no other way to count or to list a word.
//!
//! Nor does the time tell: whoever looks through words sees only those of their own lists, and a search
//! gives up after so many entries of readable pages, never after so many seconds. What is left is one entry
//! for each hidden page that has a whole word that was typed, a few nanoseconds.
//!
//! Not everybody who can read a page is told what people say about it. A page with comments is stored once with and once
//! without them, and a view has one of the two (`Edition`). To the other one it is like any page that is hidden.
//!
//! An index can be behind the database. It says what may be a result; whether a page may be shown, the
//! database has to say at that moment.
//!
//! # What an index is
//!
//! A copy, which can be made again at any time. It has the words of all pages and where they stand, so its
//! files need the same protection as the database. Titles and texts for display come from there. Any doubt
//! about an index ends in a rebuild and never in a repair: [`Index::open`] reads every byte once, and a panic or an
//! error while reading becomes [`Broken::Damaged`]. All functions here block; run them where that is allowed.
//!
//! Files are damaged while an index is open too. So they are read piece by piece and never mapped into memory,
//! and each piece is compared with its checksum on the way: a search of a damaged file fails, a file that was cut
//! off stops nobody, and nothing damaged is ever copied into a new file.
//!
//! An index that is open keeps its folder open and none of its files, which are opened for each piece. A file that
//! is not needed any more stays until the last view that reads it is gone. The folder can be renamed meanwhile:
//! searches go on, only a writer cannot be made. **Once the folder is removed, whatever still reads there says
//! [`Broken::Damaged`]**, which then says nothing about the index that took its place.
//!
//! Only this crate knows Tantivy, which stores the words. The rules for words are those of `zettel-text`, and
//! those for understanding, matching and ranking are those of `zettel-find`, as in the browser.

mod answers;
mod bounds;
mod broken;
mod cache;
mod columns;
mod content;
mod dated;
mod docs;
mod edition;
mod effort;
mod files;
mod forms;
mod in_use;
mod index;
mod listed;
mod lists;
mod matches;
mod near;
mod nearest;
mod open;
mod outlook;
mod page;
mod pages_with;
mod people;
mod places;
mod ranking;
mod readable;
mod runs;
mod schema;
mod seal;
mod search;
mod segment;
mod stamp;
mod starts;
mod title_words;
mod tokens;
mod top;
mod tree;
mod view;
mod wanted;

#[cfg(test)]
mod testing;

pub use bounds::Coverage;
pub use broken::{Broken, Cause};
pub use dated::{Dated, Order};
pub use edition::EDITIONS;
pub use index::{Index, Size, WRITER_MEMORY, Writer};
pub use lists::{Comments, ReadableLists};
pub use matches::{Candidate, Elsewhere, Matches, Respelling};
pub use nearest::{Kept, Near, NearPiece, Nearest, Nearness, Passages};
pub use open::{Opened, RebuildReason};
pub use page::{Moment, Page, Stored, Tag, Version};
pub use people::People;
pub use ranking::{Judges, Ranked, Which, ranked};
pub use schema::INDEX_FORMAT;
pub use search::Search;
pub use view::ReadableView;
pub use wanted::{Asker, Filters, LookIn, OwnPage};
