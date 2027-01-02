//! Public links: an address by which anybody reads a page, without an account.
//!
//! The first part is for the people who make such links, the second for whoever opens one. What a visitor gets
//! has types of its own. They hold no id of anything that the link does not show, and nothing about the people
//! who write: a new kind of block has to be decided about here before a visitor sees any of it.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::body::decided;
use crate::parts::wire_list;
use crate::words::words;
use crate::{
    BlockColor, CellKind, CellSpan, CodeLanguage, DisplayName, FileId, HeadingLevel, HtmlHeight,
    Icon, ImageAlign, ImageWidth, Indent, LinkHref, LongLines, PageId, PageKind, PageTitle, Person,
    PreviewDescription, PreviewHost, PreviewTitle, PublicDatabase, PublicLinkId, PublicNamedValue,
    SecretUrl, StoredFile, Timestamp, TodoState, WebLink,
};

/// Which pages a public link shows. Of the pages below only those that are shared like the page, or with more
/// people. A restricted one is not shown, nor is anything below that.
///
/// They are in order: the later one shows more.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum PublicReach {
    Page,
    PageAndBelow,
    /// Also the columns and the values of the databases among them. Without that a database is its text and a list of its rows.
    PageBelowAndValues,
}

words! { PublicReach {
    Page = "page", PageAndBelow = "page_and_below", PageBelowAndValues = "page_below_and_values"
} }

impl PublicReach {
    /// Whether the pages below are shown.
    #[must_use]
    pub const fn has_below(self) -> bool {
        match self {
            Self::Page => false,
            Self::PageAndBelow | Self::PageBelowAndValues => true,
        }
    }

    /// Whether the columns and the values of databases are shown.
    #[must_use]
    pub const fn has_values(self) -> bool {
        match self {
            Self::Page | Self::PageAndBelow => false,
            Self::PageBelowAndValues => true,
        }
    }
}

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

crate::newtypes::wire_name! {
    /// What tells one public link of a page from the others, for the people who made them. A visitor never
    /// sees it.
    PublicLinkName, "name of a link", max = 100
}

/// What somebody decides about a public link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PublicLinkSettings {
    /// `null`: it has no name, which has to be said.
    #[serde(deserialize_with = "decided")]
    #[schema(required = true)]
    pub name: Option<PublicLinkName>,
    pub shows: PublicReach,
    /// When the link ends by itself. `null`: never, which has to be said.
    #[serde(deserialize_with = "decided")]
    #[schema(required = true)]
    pub ends_at: Option<Timestamp>,
}

impl PublicLinkSettings {
    /// How many public links one page has at most.
    pub const MAX_PER_PAGE: usize = 20;
}

/// Whether a public link opens its page now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum PublicLinkStanding {
    Open,
    /// The sign-in provider has let go whoever keeps it. It opens nothing, and does again when they are back, or when
    /// somebody else with full access to the page changes it and so keeps it.
    Rests,
}

/// Whether the address of a public link can be shown again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum PublicLinkAddress {
    /// The server keeps it. Whoever has full access to the page can ask for it.
    Kept,
    /// It was shown when it was made, and is kept nowhere: the link is from before every address was kept. A new
    /// address takes its place, and is kept.
    ShownOnce,
}

/// A public link of a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PublicLink {
    pub id: PublicLinkId,
    pub settings: PublicLinkSettings,
    pub standing: PublicLinkStanding,
    pub address: PublicLinkAddress,
    /// `null` if nobody knows.
    pub made_by: Option<Person>,
    pub made_at: Timestamp,
    /// Who answers for it: whoever made it, or changed it last. It ends when they have no full access to the
    /// page any more, leave the workspace, or have their account disabled by an admin.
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

wire_list! {
    /// How a page can be read without an account: its own links, the newest first. There are 20 at most.
    PagePublicLinks of PublicLink, whole, {
        allowed: PublicLinksAllowed,
        /// The pages above whose links show this page too, the nearest first, each once.
        above: Vec<PublicAbove>,
    }
}

/// A public link and its address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct CreatedPublicLink {
    pub link: PublicLink,
    pub address: SecretUrl,
}

/// The address of a public link, for whoever asks for it again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ShownAddress {
    Address {
        address: SecretUrl,
    },
    /// The server cannot show it: nothing is kept of it, or it was sealed with another secret key than the one that
    /// the server has now. The second can happen to a link that is listed as `kept`. A new address can be made.
    ShownOnce,
}

/// The page that a public link was made for, as an admin sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PublicLinkPage {
    Page {
        page_id: PageId,
        title: PageTitle,
        icon: Option<Icon>,
    },
    /// One that the reader may not open. Neither its id nor its title is sent, and the link has no name here.
    HiddenPage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct WorkspacePublicLink {
    pub page: PublicLinkPage,
    pub link: PublicLink,
}

wire_list! {
    /// The public links of a workspace, the newest first.
    WorkspacePublicLinks of WorkspacePublicLink, after PublicLinkId, at most 100, {
        allowed: PublicLinksAllowed,
    }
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
    pub kind: PageKind,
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
    /// What a database is made of, for a link that shows that. `null` for any other page, and with any other link.
    pub database: Option<PublicDatabase>,
    /// What a row has in the columns of its database, in their order. Empty unless the link shows values, and the database too.
    pub values: Vec<PublicNamedValue>,
}

wire_list! {
    /// The pages directly below another one, in their order.
    PublicPageList of PublicPageRef, after PageId, at most 200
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
        long_lines: LongLines,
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
    /// The headings of this page, as links to them: whoever shows the page lists them.
    Contents,
    Image {
        /// One of `files`. `null` when there is no picture to show.
        file_id: Option<FileId>,
        alt: String,
        width: Option<ImageWidth>,
        align: ImageAlign,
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
    /// shows no previews, such a block is a paragraph with its line.
    LinkPreview {
        href: WebLink,
        /// What the server found behind the link when somebody who writes the page asked it to look. Nothing is
        /// fetched because a visitor reads the page.
        shown: PublicLinkPreview,
    },
    /// A line that is one link to a video, a map or music of another site, which is shown in a frame of that site once the
    /// visitor asks for it, and not before. On a server that shows none, such a block is a paragraph with its line.
    Embed {
        href: WebLink,
        /// What stands there until then, to download like one of `files`. It is not in that list.
        picture: Option<FileId>,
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
    /// The text is a formula in the notation of LaTeX.
    Math,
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
    PagePublicLinks::export_all(config)?;
    CreatedPublicLink::export_all(config)?;
    ShownAddress::export_all(config)?;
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

    /// Whoever leaves the end date out has not said that the link is for ever, nor does a link lose its name
    /// because somebody forgot it.
    #[test]
    fn a_link_without_an_end_has_to_be_meant() {
        let read = |json| serde_json::from_value::<PublicLinkSettings>(json);
        assert!(read(json!({ "name": null, "shows": "page" })).is_err());
        assert!(read(json!({ "shows": "page", "ends_at": null })).is_err());
        let for_ever = json!({ "name": null, "shows": "page_and_below", "ends_at": null });
        let for_ever = read(for_ever).unwrap();
        assert_eq!(for_ever.shows, PublicReach::PageAndBelow);
        assert_eq!((for_ever.name, for_ever.ends_at), (None, None));
    }

    #[test]
    fn a_link_with_the_pages_below_shows_more() {
        assert!(PublicReach::Page < PublicReach::PageAndBelow);
        assert!(PublicReach::PageAndBelow < PublicReach::PageBelowAndValues);
    }
}
