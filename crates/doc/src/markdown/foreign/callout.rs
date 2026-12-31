//! The line that makes a callout of a quote: `[!tip]- Title`.

use zettel_api::{BlockColor, BlockContent, Icon};

/// Whether a callout can be folded. One that is open at first is shown as any other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fold {
    None,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Head<'t> {
    pub(super) kind: &'t str,
    pub(super) fold: Fold,
    /// The beginning of the title.
    pub(super) title: &'t str,
}

impl Head<'_> {
    /// The title as far as it is known. The name of a kind stands in it if nothing else would say it: nobody knows the kind, or
    /// the callout is folded and would have no line. `goes_on`: there is more of the title behind this.
    pub(super) fn whole_title(&self, is_known: bool, goes_on: bool) -> String {
        let has_title = goes_on || !self.title.is_empty();
        match (is_known, has_title) {
            (true, true) => self.title.to_owned(),
            (true, false) if self.fold == Fold::None => String::new(),
            (true | false, false) => title_of(self.kind),
            (false, true) => format!("{}: {}", title_of(self.kind), self.title),
        }
    }
}

pub(super) fn head(line: &str) -> Option<Head<'_>> {
    let (kind, rest) = line.strip_prefix("[!")?.split_once(']')?;
    // What stands behind a bar is for a style sheet.
    let kind = kind.split('|').next().unwrap_or(kind).trim();
    if kind.is_empty() || kind.contains(['[', '\n']) {
        return None;
    }
    let (fold, title) = match rest.strip_prefix('-') {
        Some(title) => (Fold::Closed, title),
        None => (Fold::None, rest.strip_prefix('+').unwrap_or(rest)),
    };
    Some(Head {
        kind,
        fold,
        title: title.trim_start(),
    })
}

/// How a callout looks here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Look {
    pub(super) icon: &'static str,
    color: BlockColor,
}

impl Look {
    /// That of a note, which is what an unknown one looks like.
    pub(super) const NOTE: Self = Self {
        icon: "ℹ️",
        color: BlockColor::Blue,
    };

    /// All that Obsidian knows, and so the five of GitHub.
    pub(super) fn of(kind: &str) -> Option<Self> {
        let (icon, color) = match &*kind.to_lowercase() {
            "note" | "info" => return Some(Self::NOTE),
            "abstract" | "summary" | "tldr" => ("📋", BlockColor::Blue),
            "todo" => ("☑️", BlockColor::Blue),
            "tip" | "hint" => ("💡", BlockColor::Green),
            "important" => ("❗", BlockColor::Violet),
            "success" | "check" | "done" => ("✅", BlockColor::Green),
            "question" | "help" | "faq" => ("❓", BlockColor::Amber),
            "warning" | "attention" => ("⚠️", BlockColor::Amber),
            "caution" => ("🛑", BlockColor::Rose),
            "failure" | "fail" | "missing" => ("❌", BlockColor::Rose),
            "danger" | "error" => ("⚡", BlockColor::Rose),
            "bug" => ("🐛", BlockColor::Rose),
            "example" => ("📎", BlockColor::Violet),
            "quote" | "cite" => ("💬", BlockColor::Grey),
            _ => return None,
        };
        Some(Self { icon, color })
    }

    pub(super) fn callout(self) -> BlockContent {
        BlockContent::Callout {
            icon: Icon::try_from(self.icon.to_owned()).ok(),
            color: self.color,
            text: Vec::new(),
        }
    }
}

/// The name of a kind as a title.
fn title_of(kind: &str) -> String {
    let mut letters = kind.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters.as_str().chars()).collect()
}
