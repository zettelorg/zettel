//! The search index of a workspace, and finding pages in it as one person may see it.
//!
//! | Step                                                | Entry point                 |
//! | --------------------------------------------------- | --------------------------- |
//! | is there an index, and is it whole                  | [`Index::open`]             |
//! | a new one                                           | [`Index::create`]           |
//! | adding, replacing and removing pages                | [`Index::writer`]           |
//! | which state of each page it has                     | [`Index::versions`]         |
//! | what somebody may see of it                         | [`Index::view`]             |
//! | searching for a text                                | [`ReadableView::search`]    |
//! | pages by date                                       | [`ReadableView::by_date`]   |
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
//! One thing cannot be caught. The files are mapped into memory, and the system ends a process that reads a
//! mapped file behind its end. So somebody who cuts a file off while the index is open stops the whole
//! server. Nothing is lost: no text is only here, and at the next start [`Index::open`] finds the damage and
//! asks for a rebuild. Files that are deleted or replaced do no harm to an index that is open.
//!
//! Only this crate knows Tantivy, which stores the words. The rules for words are those of `zettel-text`, and
//! those for understanding, matching and ranking are those of `zettel-find`, as in the browser.

mod answers;
mod bounds;
mod broken;
mod cache;
mod columns;
mod dated;
mod docs;
mod effort;
mod files;
mod forms;
mod index;
mod listed;
mod lists;
mod matches;
mod near;
mod open;
mod outlook;
mod page;
mod pages_with;
mod people;
mod places;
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
mod view;
mod wanted;

#[cfg(test)]
mod testing;

pub use bounds::Coverage;
pub use broken::{Broken, Cause};
pub use dated::{Dated, Order};
pub use index::{Index, Size, WRITER_MEMORY, Writer};
pub use lists::ReadableLists;
pub use matches::{Candidate, Matches, Respelling};
pub use open::{Opened, RebuildReason};
pub use page::{Moment, Page, Tag, Version};
pub use people::People;
pub use schema::INDEX_FORMAT;
pub use search::Search;
pub use view::ReadableView;
pub use wanted::{Asker, Filters, LookIn, OwnPage};
