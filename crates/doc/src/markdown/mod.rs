//! Markdown to blocks, and blocks to Markdown.
//!
//! It is CommonMark with the tables, task lists, strikethrough and alerts of GitHub.
//!
//! ```
//! use zettel_doc::markdown::{Names, parse, render};
//!
//! let markdown = "# Trip\n\n- [x] book _trains_\n  1. there\n  2. back\n";
//! let trip = parse(markdown)?;
//! assert_eq!(trip.blocks.len(), 4);
//! assert_eq!(render(&trip.blocks, &Names::default())?.markdown, markdown);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # What is ours
//!
//! | Block or text                    | Markdown                                                      |
//! | -------------------------------- | ------------------------------------------------------------- |
//! | callout                          | an alert, with the icon before the text: `💡<!-- icon --> …`  |
//! | toggle                           | `<details><summary>…</summary>`, children, `</details>`       |
//! | image, file, link to a page      | `![…](zettel:file/…)`, `[…](zettel:file/…)`, `[…](zettel:page/…)`, each alone in a paragraph |
//! | mention                          | `[@Name](zettel:user/…)`                                      |
//! | underlined text                  | `<u>…</u>`                                                    |
//! | line break                       | `\` at the end of a line, or `<br>` where there is one line only |
//! | text without anything            | `<br>`, which has no break after it, where nothing would do   |
//!
//! `<!-- -->` stands where two things touch that Markdown would read as something else: between a
//! word and `**`, and behind a link that would otherwise be a block. Inside a link to a page it
//! says that the text is the author's own. Without it the text is the title of the page, which is
//! never read from Markdown.
//!
//! No other HTML means anything. It becomes text, and as text it is written.
//!
//! # What is lost
//!
//! Text never is. For everything else, both directions say what they could not keep: see [`Loss`].

mod escape;
mod inline;
mod parse;
mod render;
mod spans;
mod table;
mod toggle;

use std::collections::{BTreeMap, BTreeSet};

use zettel_api::{DisplayName, PageId, PageTitle, UserId};

pub use parse::{ParseError, Parsed, parse};
pub use render::{RenderError, Rendered, render};

/// Something that Markdown or a page has no place for. The text it was about is still there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Loss {
    /// Colours of text, and the grey of a callout.
    Color,
    Comment,
    ImageWidth,
    /// Merged cells, rows of different lengths, header cells elsewhere than in the first row or not
    /// there, and tables without any cell.
    TableLayout,
    /// Children of a block that cannot have any in Markdown, and more levels than a page has. The
    /// blocks are on a level above.
    Nesting,
    /// The number of a list item that is over 999,999,999 or belongs to a to-do.
    ListNumber,
    /// A block of a kind that this version does not know. Its text became a paragraph.
    UnknownBlock,
    /// The address of a link that is not allowed, relative ones included.
    Address,
    /// What a link shows when the pointer is over it.
    LinkTitle,
    /// An address that was defined and not used.
    LinkDefinition,
    /// A picture from the web, or one within a line, which became a link.
    Image,
    /// A heading below level 3, which became one of level 3.
    HeadingLevel,
    TableAlignment,
    /// What stood behind the language of a code block.
    CodeInfo,
}

/// Everything that was lost, each once.
pub type Losses = BTreeSet<Loss>;

/// What pages and people are called for the one who reads the Markdown. Leave out what they may not
/// see.
#[derive(Debug, Clone, Default)]
pub struct Names {
    pub pages: BTreeMap<PageId, PageTitle>,
    pub people: BTreeMap<UserId, DisplayName>,
}

/// Separates what would be read as one thing.
const SEPARATOR: &str = "<!-- -->";

/// Stands behind the icon of a callout.
const ICON: &str = "<!-- icon -->";

/// The address of a mention. No link can have it.
const USER: &str = "zettel:user/";
