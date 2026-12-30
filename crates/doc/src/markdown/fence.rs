//! What the words behind a fence say about the code inside it.

use zettel_api::{BlockContent, CodeLanguage, LongLines, MarkdownLoss};

use super::{HTML_BLOCK, Losses};

/// What a fenced or indented block of code becomes.
pub(super) enum Fence {
    Code(Option<CodeLanguage>),
    /// An HTML block, which shows what its source makes.
    Html,
}

impl Fence {
    /// `info` is empty for code that is indented.
    pub(super) fn read(info: &str, lost: &mut Losses) -> Self {
        let info = info.trim();
        match info.eq_ignore_ascii_case(HTML_BLOCK) {
            true => Self::Html,
            false => Self::Code(language(info, lost)),
        }
    }

    pub(super) fn around(self, text: String) -> BlockContent {
        match self {
            Self::Code(language) => BlockContent::Code {
                language,
                long_lines: LongLines::default(),
                text,
            },
            Self::Html => BlockContent::Html { height: None, text },
        }
    }
}

/// The first word.
fn language(info: &str, lost: &mut Losses) -> Option<CodeLanguage> {
    let is_end = |c: char| c.is_whitespace() || matches!(c, ',' | '{');
    let name = info.split(is_end).next().unwrap_or_default();
    let language = (name.len() <= CodeLanguage::MAX_CHARS)
        .then(|| CodeLanguage::try_from(name.to_owned()).ok())
        .flatten();
    if language.as_ref().map_or("", CodeLanguage::as_str) != info.to_ascii_lowercase() {
        lost.insert(MarkdownLoss::CodeInfo);
    }
    language
}
