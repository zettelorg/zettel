//! What each HTML element means to the conversion.

use super::instructions::PHP_ELEMENT;
use crate::document::{Color, HeadingLevel, Mark};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Paragraph,
    Heading(HeadingLevel),
    List(ListKind),
    Quote,
    Aside,
    Details,
    Preformatted,
    Rule,
    Table,
    Figure,
    Image,
    /// An image with other files for it to choose from.
    Picture,
    Embed,
    LineBreak,
    Formatting(Mark),
    /// `span` and `font`, which carry formatting in classes and attributes.
    Styled,
    Link,
    Input,
    Head,
    /// Scripts and stylesheets.
    Active,
    /// A block that only groups others.
    Group,
    /// `q`, which a browser shows with quotation marks.
    Quotation,
    /// Inline content without formatting of its own.
    Phrase,
    /// A block without a counterpart.
    UnknownBlock,
    /// An inline element without a counterpart.
    UnknownPhrase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ListKind {
    Bulleted,
    Numbered,
}

/// The usual highlighter yellow, for `<mark>`, which names no colour.
const HIGHLIGHT: Color = Color {
    red: 255,
    green: 255,
    blue: 0,
};

impl Kind {
    pub(super) fn of(tag: &str) -> Self {
        block_kind(tag)
            .or_else(|| inline_kind(tag))
            .unwrap_or(Self::UnknownPhrase)
    }

    /// Whether HTML has an element of this name.
    pub(super) fn is_known(tag: &str) -> bool {
        block_kind(tag).or_else(|| inline_kind(tag)).is_some()
    }

    /// Whether the element only formats the text in it.
    pub(super) fn is_text_style(tag: &str) -> bool {
        matches!(tag, "sub" | "sup" | "small" | "big")
    }

    /// Whether the element is certain to run on within a line. An unknown one may not.
    pub(super) fn runs_on(tag: &str) -> bool {
        let kind = Self::of(tag);
        Self::is_text_style(tag)
            || matches!(
                kind,
                Self::Formatting(_) | Self::Styled | Self::Link | Self::Image | Self::Input
            )
            || matches!(kind, Self::Phrase | Self::Quotation | Self::Picture)
    }

    /// Whether the element starts and ends a line.
    pub(super) fn is_block(tag: &str) -> bool {
        block_kind(tag).is_some()
    }
}

fn block_kind(tag: &str) -> Option<Kind> {
    Some(match tag {
        "p" => Kind::Paragraph,
        "h1" => Kind::Heading(HeadingLevel::One),
        "h2" => Kind::Heading(HeadingLevel::Two),
        "h3" => Kind::Heading(HeadingLevel::Three),
        "h4" => Kind::Heading(HeadingLevel::Four),
        "h5" => Kind::Heading(HeadingLevel::Five),
        "h6" => Kind::Heading(HeadingLevel::Six),
        "ul" | "menu" => Kind::List(ListKind::Bulleted),
        "ol" => Kind::List(ListKind::Numbered),
        "blockquote" => Kind::Quote,
        "aside" => Kind::Aside,
        "details" => Kind::Details,
        "pre" | PHP_ELEMENT => Kind::Preformatted,
        "hr" => Kind::Rule,
        "table" => Kind::Table,
        "figure" => Kind::Figure,
        "head" => Kind::Head,
        "script" | "style" => Kind::Active,
        "html" | "body" | "div" | "main" | "article" | "header" | "footer" | "nav" | "section"
        | "center" | "address" | "hgroup" | "li" | "summary" | "figcaption" | "caption"
        | "thead" | "tbody" | "tfoot" | "tr" | "td" | "th" => Kind::Group,
        "dl" | "dt" | "dd" | "fieldset" | "legend" | "form" | "dialog" | "option" => {
            Kind::UnknownBlock
        }
        _ => return None,
    })
}

fn inline_kind(tag: &str) -> Option<Kind> {
    Some(match tag {
        "br" => Kind::LineBreak,
        "strong" | "b" => Kind::Formatting(Mark::Bold),
        "em" | "i" | "cite" | "dfn" | "var" => Kind::Formatting(Mark::Italic),
        "u" | "ins" => Kind::Formatting(Mark::Underline),
        "s" | "strike" | "del" => Kind::Formatting(Mark::Strike),
        "code" | "kbd" | "samp" | "tt" => Kind::Formatting(Mark::Code),
        "mark" => Kind::Formatting(Mark::Background(HIGHLIGHT)),
        "span" | "font" => Kind::Styled,
        "a" => Kind::Link,
        "img" => Kind::Image,
        "input" => Kind::Input,
        "oembed" | "iframe" | "video" | "audio" | "embed" | "object" => Kind::Embed,
        "label" | "abbr" | "time" | "data" | "bdi" | "bdo" | "wbr" => Kind::Phrase,
        "picture" => Kind::Picture,
        "q" => Kind::Quotation,
        _ => return None,
    })
}
