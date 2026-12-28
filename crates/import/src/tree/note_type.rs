//! Trilium's note types.

use std::fmt;

/// What kind of note this is, as named by the export's `type` field.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NoteType {
    /// Rich text.
    Text,
    /// Source code or any other plain text.
    Code,
    /// An uploaded file.
    File,
    /// An uploaded image.
    Image,
    /// A container that shows its children: a plain book, or a collection view.
    Book,
    /// An Excalidraw drawing.
    Canvas,
    /// A Mermaid diagram.
    Mermaid,
    /// A mind map.
    MindMap,
    /// A relation map.
    RelationMap,
    /// A note rendered by a script.
    Render,
    /// A saved search.
    Search,
    /// An embedded web page.
    WebView,
    /// The link map.
    NoteMap,
    /// A launch-bar entry.
    Launcher,
    /// A built-in help page.
    Doc,
    /// A built-in widget.
    ContentWidget,
    /// A spreadsheet.
    Spreadsheet,
    /// Any type this crate does not know, kept as written. Empty if the export names none.
    Other(String),
}

impl NoteType {
    pub(super) fn from_export(name: &str) -> Self {
        match name {
            "text" => Self::Text,
            "code" => Self::Code,
            "file" => Self::File,
            "image" => Self::Image,
            "book" => Self::Book,
            "canvas" => Self::Canvas,
            "mermaid" => Self::Mermaid,
            "mindMap" => Self::MindMap,
            "relationMap" => Self::RelationMap,
            "render" => Self::Render,
            "search" => Self::Search,
            "webView" => Self::WebView,
            "noteMap" => Self::NoteMap,
            "launcher" => Self::Launcher,
            "doc" => Self::Doc,
            "contentWidget" => Self::ContentWidget,
            "spreadsheet" => Self::Spreadsheet,
            other => Self::Other(other.to_owned()),
        }
    }

    /// The name the export uses.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Text => "text",
            Self::Code => "code",
            Self::File => "file",
            Self::Image => "image",
            Self::Book => "book",
            Self::Canvas => "canvas",
            Self::Mermaid => "mermaid",
            Self::MindMap => "mindMap",
            Self::RelationMap => "relationMap",
            Self::Render => "render",
            Self::Search => "search",
            Self::WebView => "webView",
            Self::NoteMap => "noteMap",
            Self::Launcher => "launcher",
            Self::Doc => "doc",
            Self::ContentWidget => "contentWidget",
            Self::Spreadsheet => "spreadsheet",
            Self::Other(name) => name,
        }
    }
}

impl fmt::Display for NoteType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
