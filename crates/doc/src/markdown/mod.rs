//! Markdown to blocks, and blocks to Markdown.
//!
//! It is CommonMark with the tables, task lists, strikethrough and alerts of GitHub.
//!
//! ```
//! use zettel_doc::markdown::{Names, parse, render};
//!
//! let markdown = "# Trip\n\n- [x] book _trains_\n  1. there\n  2. back\n";
//! let nobody = Names::default();
//! let trip = parse(markdown, &nobody)?;
//! assert_eq!(trip.blocks.len(), 4);
//! assert_eq!(render(&trip.blocks, &nobody)?.markdown, markdown);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! [`rewrite()`] changes a page that is there already: what Markdown cannot say stays on everything that
//! did not change.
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
//! says that the text is the author's own, even if it is the title of the page.
//!
//! No other HTML means anything. It becomes text, and as text it is written.
//!
//! # What is lost
//!
//! Text never is. For everything else, both directions say what they could not keep: see [`MarkdownLoss`].

mod escape;
mod inline;
mod merge;
mod pairs;
mod parse;
mod render;
mod rewrite;
mod spans;
mod table;
mod toggle;

use std::collections::{BTreeMap, BTreeSet};

use zettel_api::{DisplayName, MarkdownLoss, PageId, PageTitle, UserId};

pub use parse::{ParseError, Parsed, parse};
pub use render::{RenderError, Rendered, render};
pub use rewrite::{Rewrite, RewriteError, Rewritten, rewrite};

/// Everything that was lost, each once.
pub type Losses = BTreeSet<MarkdownLoss>;

/// What pages and people are called for the one who reads or writes the Markdown. Leave out what they
/// may not see.
///
/// Reading needs them too. The text of a link to a page or a person is not kept if it is what we would
/// write there, since that changes with the title. Any other text is the author's, and stays. To find
/// out which names Markdown needs, read it without any and ask [`links()`](crate::blocks::links()).
#[derive(Debug, Clone, Default)]
pub struct Names {
    pub pages: BTreeMap<PageId, PageTitle>,
    pub people: BTreeMap<UserId, DisplayName>,
}

impl Names {
    /// The text of a link to a page.
    fn page(&self, id: PageId) -> &str {
        let title = self.pages.get(&id).map(|title| title.as_str());
        title.filter(|title| !title.is_empty()).unwrap_or("Page")
    }

    /// The text of a mention, without the `@`.
    fn person(&self, id: UserId) -> &str {
        self.people.get(&id).map_or("Someone", |name| name.as_str())
    }
}

/// Separates what would be read as one thing.
const SEPARATOR: &str = "<!-- -->";

/// Stands behind the icon of a callout.
const ICON: &str = "<!-- icon -->";

/// The address of a mention. No link can have it.
const USER: &str = "zettel:user/";
