//! Public links: an address by which anybody reads a page, without an account.
//!
//! The first part is for the people who make such links, the second for whoever opens one. What a visitor gets
//! has types of its own. They hold no id of anything that the link does not show, and nothing about the people
//! who write: a new kind of block has to be decided about here before a visitor sees any of it.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::body::decided;
use crate::words::words;
use crate::{
    AccessLevel, BlockColor, CellKind, CellSpan, CodeLanguage, DisplayName, FileId, HeadingLevel,
    HtmlHeight, Icon, ImageWidth, Indent, LinkHref, PageId, PageTitle, Person, PreviewDescription,
    PreviewHost, PreviewTitle, PublicLinkId, SecretUrl, StoredFile, Timestamp, TodoState, WebLink,
};

/// Which pages a public link shows. Of the pages below only those that are shared like the page, or with more
/// people. A restricted one is not shown, nor is anything below that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum PublicReach {
    Page,
    PageAndBelow,
}

words! { PublicReach { Page = "page", PageAndBelow = "page_and_below" } }

/// What the caller says to a page that anybody could read afterwards, because of the public link of a page above it. `ask`,
/// and nothing at all, refuses that with `would_be_public`. `accept` agrees, for a person: a program cannot.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum PublicConsent {
    #[default]
    Ask,
    Accept,
}

/// What somebody decides about a public link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PublicLinkSettings {
    pub shows: PublicReach,
    /// When the link ends by itself. `null`: never, which has to be said.
    #[serde(deserialize_with = "decided")]
    #[schema(required = true)]
    pub ends_at: Option<Timestamp>,
}

/// The public link of a page. Its address is shown only when it is made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PublicLink {
    pub id: PublicLinkId,
    pub settings: PublicLinkSettings,
    /// `null` once that account is deleted.
    pub made_by: Option<Person>,
    pub made_at: Timestamp,
    /// Who answers for it: whoever made it, or changed it last. It ends when they have no full access to the
    /// page any more, leave the workspace, or have their account disabled.
    pub kept_by: Person,
    /// About how often somebody opened it. Who that was is not known.
    pub opened: u32,
    pub last_opened_at: Option<Timestamp>,
}

/// Whether there can be public links here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum PublicLinksAllowed {
    Yes,
    /// The admins of the workspace have turned them off.
    OffInWorkspace,
    /// Whoever runs the server has turned them off.
    OffOnServer,
}

/// A page above that has a public link which shows this page as well.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PublicAbove {
    Page {
        page_id: PageId,
        title: PageTitle,
    },
    /// One that the reader may not open.
    HiddenPage,
}

/// How a page can be read without an account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PagePublicLink {
    pub allowed: PublicLinksAllowed,
    /// The page's own link; `null` if it has none.
    pub link: Option<PublicLink>,
    /// The nearest first.
    pub above: Vec<PublicAbove>,
}

/// A public link and its address, which nobody can see again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct CreatedPublicLink {
    pub link: PublicLink,
    pub address: SecretUrl,
}

/// The page that a public link was made for, as an admin sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PublicLinkPage {
    Page {
        page_id: PageId,
        title: PageTitle,
        icon: Option<Icon>,
        /// What the caller may do with the page. Ending its link takes `full`, from an admin too.
        level: AccessLevel,
    },
    /// One that the reader may not open. Neither its id nor its title is sent.
    HiddenPage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct WorkspacePublicLink {
    pub page: PublicLinkPage,
    pub link: PublicLink,
}

/// Up to 100 public links of a workspace, the newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct WorkspacePublicLinks {
    pub allowed: PublicLinksAllowed,
    pub links: Vec<WorkspacePublicLink>,
    /// The last id of this part, to ask for the next one with; `null` on the last part.
    pub next: Option<PublicLinkId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum PublicLinksSwitch {
    On,
    /// Ends every public link of the workspace.
    Off,
}

/// Whether a workspace has public links at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SetPublicLinks {
    pub public_links: PublicLinksSwitch,
}

/// A page that a public link shows, as a name to click on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PublicPageRef {
    pub page_id: PageId,
    pub title: PageTitle,
    pub icon: Option<Icon>,
}

/// A page as a visitor reads it: the text as it was some seconds after the last edit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PublicPage {
    pub page: PublicPageRef,
    /// The way back: from the page that the link was made for down to the one above this one. Empty for the
    /// former.
    pub path: Vec<PublicPageRef>,
    /// Whether the link shows pages below. With `page` there is no use in asking for them.
    pub shows: PublicReach,
    /// From top to bottom. What is inside a block comes right after it, with a larger `indent`.
    pub blocks: Vec<PublicBlock>,
    /// The pages that the text links to, each once.
    pub linked: Vec<PublicPageRef>,
    /// The names of the people that the text mentions, each once.
    pub people: Vec<DisplayName>,
    /// The pictures and files in the text, each once.
    pub files: Vec<StoredFile>,
}

/// Up to 200 pages directly below another one, in their order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PublicPageList {
    pub pages: Vec<PublicPageRef>,
    /// The last id of this part, to ask for the next one with; `null` on the last part.
    pub next: Option<PageId>,
}

/// One block of a page, for a visitor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PublicBlock {
    pub indent: Indent,
    pub content: PublicContent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PublicContent {
    Paragraph {
        text: Vec<PublicInline>,
    },
    Heading {
        level: HeadingLevel,
        text: Vec<PublicInline>,
    },
    Bulleted {
        text: Vec<PublicInline>,
    },
    Numbered {
        /// The number of this item. `null` goes on from the item before, or begins at 1.
        start: Option<u32>,
        text: Vec<PublicInline>,
    },
    Todo {
        state: TodoState,
        text: Vec<PublicInline>,
    },
    Toggle {
        text: Vec<PublicInline>,
    },
    Quote {
        text: Vec<PublicInline>,
    },
    Callout {
        icon: Option<Icon>,
        color: BlockColor,
        text: Vec<PublicInline>,
    },
    /// Code as it was typed. A visitor is shown it in the colours of its language, and a diagram as its picture.
    Code {
        language: Option<CodeLanguage>,
        text: String,
    },
    /// HTML that somebody wrote, as they wrote it. A visitor is shown what it shows, in the frame of this server
    /// where no script of it runs and from which nothing reaches the page.
    Html {
        /// `null` is as high as what it shows, within limits.
        height: Option<HtmlHeight>,
        /// The source.
        text: String,
    },
    Divider,
    Image {
        /// One of `files`. `null` when there is no picture to show.
        file_id: Option<FileId>,
        alt: String,
        width: Option<ImageWidth>,
    },
    File {
        /// One of `files`. `null` when there is no file to give.
        file_id: Option<FileId>,
        name: String,
    },
    /// A link to a page on a line of its own.
    PageLink {
        /// One of `linked`. `null` for a page that the link does not show, whatever the reason: it has no
        /// title and leads nowhere.
        page_id: Option<PageId>,
    },
    /// A line that is one link to another site, as a card. Where the server has nothing to show on one, or
    /// shows no previews, such a block is a paragraph with its line, and so is one that shows a player: a visitor
    /// gets no player.
    LinkPreview {
        href: WebLink,
        /// What the server found behind the link when somebody who writes the page asked it to look. Nothing is
        /// fetched because a visitor reads the page.
        shown: PublicLinkPreview,
    },
    Table {
        rows: Vec<PublicTableRow>,
    },
    /// Something that can only be shown as its text.
    Unsupported {
        text: String,
    },
}

/// What a link leads to, as [`LinkPreviewContent`](crate::LinkPreviewContent) says it, without the time when it
/// was fetched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PublicLinkPreview {
    pub title: Option<PreviewTitle>,
    pub description: Option<PreviewDescription>,
    pub host: PreviewHost,
    /// To download like one of `files`. It is not in that list.
    pub picture: Option<FileId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PublicTableRow {
    pub cells: Vec<PublicTableCell>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PublicTableCell {
    pub kind: CellKind,
    pub columns: CellSpan,
    pub rows: CellSpan,
    pub text: Vec<PublicInline>,
}

/// A piece of a line of text, for a visitor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PublicInline {
    Text {
        text: String,
        marks: Vec<PublicMark>,
    },
    LineBreak,
    Mention {
        /// The place of the name in `people`, from 0. `null` for somebody who is not in the workspace.
        person: Option<u32>,
    },
    PageLink {
        /// As for the block.
        page_id: Option<PageId>,
    },
}

/// The look of a piece of text, for a visitor. That there is a comment is not said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PublicMark {
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    /// An address outside of this server's workspaces.
    Link {
        href: LinkHref,
    },
    /// Leads to one of `linked`.
    Page {
        page_id: PageId,
    },
    /// Gives one of `files`.
    File {
        file_id: FileId,
    },
    Color {
        text: Option<BlockColor>,
        background: Option<BlockColor>,
    },
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    PublicLinkSettings::export_all(config)?;
    PagePublicLink::export_all(config)?;
    CreatedPublicLink::export_all(config)?;
    WorkspacePublicLinks::export_all(config)?;
    SetPublicLinks::export_all(config)?;
    PublicPage::export_all(config)?;
    PublicPageList::export_all(config)?;
    PublicConsent::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Whoever leaves the end date out has not said that the link is for ever.
    #[test]
    fn a_link_without_an_end_has_to_be_meant() {
        let read = |json| serde_json::from_value::<PublicLinkSettings>(json);
        assert!(read(json!({ "shows": "page" })).is_err());
        let for_ever = read(json!({ "shows": "page_and_below", "ends_at": null })).unwrap();
        assert_eq!(for_ever.shows, PublicReach::PageAndBelow);
        assert_eq!(for_ever.ends_at, None);
    }
}
