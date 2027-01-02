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
//! [`read_foreign()`] reads what other programs have written, with links between files and what their dialects have beyond this.
//!
//! [`rewrite()`] changes a page that is there already: what Markdown cannot say stays on everything that
//! did not change. [`render_at()`] writes Markdown that leaves Zettel, with links that work in a folder of
//! files.
//!
//! # What is ours
//!
//! | Block or text                    | Markdown                                                      |
//! | -------------------------------- | ------------------------------------------------------------- |
//! | callout                          | an alert, with the icon before the text: `💡<!-- icon --> …`  |
//! | toggle                           | `<details><summary>…</summary>`, children, `</details>`       |
//! | image, file, link to a page      | `![…](zettel:file/…)`, `[…](zettel:file/…)`, `[…](zettel:page/…)`, each alone in a paragraph |
//! | the headings of the page         | `[TOC]` alone in a paragraph; `[[_TOC_]]` is read, too        |
//! | HTML block                       | a fence with `html preview` behind it                         |
//! | rows of a database               | a link to its page, alone in a paragraph, with `"database"` behind its address, or with that and the id of a view: `[…](zettel:page/… "database 0190…")` |
//! | formula as a block              | a fence with `math` behind it; a paragraph between two `$$` is read, too |
//! | formula in a line               | code between two `$`: `` $`x^2`$ ``. A `$` alone means nothing |
//! | link preview, embed              | a paragraph that is one link, with `"preview"` or `"embed"` behind its address: `[…](https://… "preview")` |
//! | mention                          | `[@Name](zettel:user/…)`                                      |
//! | underlined text                  | `<u>…</u>`                                                    |
//! | line break                       | `\` at the end of a line, or `<br>` where there is one line only |
//! | text without anything            | `<br>`, which has no break after it, where nothing would do   |
//!
//! `<!-- -->` stands where two things touch that Markdown would read as something else: between a
//! word and `**`, and behind a link that would otherwise be a block. Inside a link to a page it
//! says that the text is the author's own, even if it is the title of the page.
//!
//! No other HTML means anything. It becomes text, and as text it is written: a `<` of a page's text is
//! `&lt;`, and a `&` that could begin the name of a character is `&amp;`. The older kinds of Markdown read
//! those as text too, and know no backslash before either.
//!
//! The line of a toggle stands inside of HTML, where whoever reads Markdown takes nothing for Markdown and no
//! backslash counts. So its Markdown is written there as HTML writes text, `&amp;`, `&lt;` and `&gt;`, and
//! read back from that. No other text of a page stands in a block of HTML.
//!
//! # What is lost
//!
//! Text never is. For everything else, both directions say what they could not keep: see [`MarkdownLoss`].

mod addresses;
mod escape;
mod exchange;
mod fence;
mod files;
mod foreign;
mod formula;
mod icon;
mod inline;
mod masked;
mod merge;
mod names;
mod pairs;
mod parse;
mod parts;
mod reading;
mod remark;
mod render;
mod rewrite;
mod shown;
mod signs;
mod spans;
mod table;
mod toggle;
mod weight;

use std::collections::BTreeSet;

use zettel_api::MarkdownLoss;

pub use exchange::{Exchange, Exchanged, Occurs};
pub use files::{
    Filled, NoSuchFile, WithFiles, file_block, file_line, fill, names_files, uploaded,
};
pub use foreign::{
    Address, Changed, Changes, Dialect, Foreign, Glance, Leads, Surroundings, Told, glance,
    picture_width, read_foreign, read_foreign_line, weigh_foreign,
};
pub use masked::Masked;
pub use names::{Names, NamesFingerprint, Places, RelativeAddress};
pub use parse::{ParseError, Parsed, parse};
pub use reading::{NamedThere, OtherWords, Reading, parse_as};
pub use remark::{RemarkError, remark, render_remark};
pub use render::{RenderError, Rendered, render, render_at};
pub use rewrite::{Rewrite, RewriteError, Rewritten, count_places, rewrite};
pub use weight::weigh_markdown;

/// Everything that was lost, each once.
pub type Losses = BTreeSet<MarkdownLoss>;

/// Separates what would be read as one thing.
const SEPARATOR: &str = "<!-- -->";

/// Stands behind the icon of a callout.
const ICON: &str = "<!-- icon -->";

/// What stands behind the fence of an HTML block. Without the second word it is code.
const HTML_BLOCK: &str = "html preview";

/// The list of the headings of a page, on a line of its own, as many programs write it. Text that says this has a
/// backslash before each bracket.
const CONTENTS: &str = "[TOC]";

/// What every address begins with that names something by its id.
const OURS: &str = "zettel:";

/// The address of a mention. No link can have it.
const USER: &str = "zettel:user/";
