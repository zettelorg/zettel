//! What nodes, marks and attributes are called in a document.

/// Gives an enum its names in a document, both ways.
macro_rules! named {
    ($(#[$meta:meta])* $type:ident { $($variant:ident = $name:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum $type {
            $($variant),+
        }

        impl $type {
            pub(crate) const ALL: &'static [Self] = &[$(Self::$variant),+];

            pub(crate) const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name),+
                }
            }

            pub(crate) fn from_name(name: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|kind| kind.name() == name)
            }
        }
    };
}

named! {
    /// The nodes below the document.
    NodeKind {
        TextBlock = "textBlock",
        CodeBlock = "codeBlock",
        Divider = "divider",
        Image = "image",
        File = "file",
        PageBlock = "pageBlock",
        DatabaseBlock = "databaseBlock",
        Table = "table",
        TableRow = "tableRow",
        TableCell = "tableCell",
        TableHeader = "tableHeader",
        HardBreak = "hardBreak",
        Mention = "mention",
        PageLink = "pageLink",
        Contents = "contents",
    }
}

named! {
    MarkKind {
        Bold = "bold",
        Italic = "italic",
        Underline = "underline",
        Strike = "strike",
        Code = "code",
        Link = "link",
        Color = "color",
        Comment = "comment",
        Math = "math",
    }
}

/// The language and the `view` of a block of code that is an HTML block.
pub(crate) const AS_HTML: &str = "html";

pub(crate) mod attribute {
    pub(crate) const ID: &str = "id";
    pub(crate) const INDENT: &str = "indent";
    pub(crate) const KIND: &str = "kind";
    pub(crate) const LEVEL: &str = "level";
    pub(crate) const CHECKED: &str = "checked";
    pub(crate) const ICON: &str = "icon";
    pub(crate) const COLOR: &str = "color";
    pub(crate) const START: &str = "start";
    pub(crate) const LANGUAGE: &str = "language";
    /// What becomes of long lines of code.
    pub(crate) const LONG_LINES: &str = "longLines";
    /// Whether code is shown as what it makes.
    pub(crate) const VIEW: &str = "view";
    pub(crate) const HEIGHT: &str = "height";
    pub(crate) const FILE_ID: &str = "fileId";
    pub(crate) const ALT: &str = "alt";
    pub(crate) const WIDTH: &str = "width";
    /// Where on its line a picture is.
    pub(crate) const ALIGN: &str = "align";
    /// How large a picture is in its own pixels, so that its place is known before it has loaded.
    pub(crate) const NATURAL_WIDTH: &str = "naturalWidth";
    pub(crate) const NATURAL_HEIGHT: &str = "naturalHeight";
    pub(crate) const NAME: &str = "name";
    pub(crate) const PAGE_ID: &str = "pageId";
    /// Which view of a database is shown.
    pub(crate) const VIEW_ID: &str = "viewId";
    pub(crate) const USER_ID: &str = "userId";
    pub(crate) const COLUMNS: &str = "colspan";
    pub(crate) const ROWS: &str = "rowspan";
    pub(crate) const COLUMN_WIDTHS: &str = "colwidth";

    // Of marks.
    pub(crate) const HREF: &str = "href";
    pub(crate) const TEXT: &str = "text";
    pub(crate) const BACKGROUND: &str = "background";
    pub(crate) const THREAD_ID: &str = "threadId";
}
