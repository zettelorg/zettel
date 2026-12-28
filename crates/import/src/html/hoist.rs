//! Taking pictures out of the markup before it is parsed.
//!
//! A pasted photo is megabytes of Base64 inside an attribute. The parser's budget could mistake its
//! slashes for a flood of attributes, so the content is swapped for a short marker and put back
//! afterwards.

use std::borrow::Cow;
use std::collections::HashSet;

use crate::document::is_base64_digit;

/// Shorter pictures are left in place.
const MIN_BYTES: usize = 256;

const BEFORE_CONTENT: &str = ";base64,";

/// Longest `data:` prefix that is recognised.
const MAX_PREFIX_BYTES: usize = 200;

/// Markup without its embedded content.
#[derive(Debug)]
pub(super) struct Hoisted<'a> {
    pub(super) html: Cow<'a, str>,
    /// The size of the markup before anything was taken out.
    pub(super) size: usize,
    contents: Vec<&'a str>,
    /// Delimits a marker. It does not occur in the original markup.
    marker: Option<char>,
}

impl<'a> Hoisted<'a> {
    pub(super) fn new(html: &'a str) -> Self {
        let marker = unused_character(html).filter(|_| html.contains(BEFORE_CONTENT));
        let mut hoisted = Self {
            html: Cow::Borrowed(html),
            size: html.len(),
            contents: Vec::new(),
            marker,
        };
        let Some(marker) = marker else {
            return hoisted;
        };
        let mut kept = String::new();
        let mut rest = html;
        while let Some(start) = rest.find(BEFORE_CONTENT) {
            let (before, content) = rest.split_at(start + BEFORE_CONTENT.len());
            let (content, after) = content.split_at(content_length(before, content));
            kept.push_str(before);
            if content.len() < MIN_BYTES {
                kept.push_str(content);
            } else {
                kept.push_str(&format!("{marker}{}{marker}", hoisted.contents.len()));
                hoisted.contents.push(content);
            }
            rest = after;
        }
        if !hoisted.contents.is_empty() {
            kept.push_str(rest);
            hoisted.html = Cow::Owned(kept);
        }
        hoisted
    }

    /// `text`, a part of the markup, with everything put back.
    pub(super) fn restore(&self, text: &str) -> Option<String> {
        let marker = self.marker.filter(|marker| text.contains(*marker))?;
        let mut restored = String::new();
        for (position, part) in text.split(marker).enumerate() {
            let content = match position % 2 {
                1 => part.parse().ok().and_then(|n: usize| self.contents.get(n)),
                _ => None,
            };
            restored.push_str(content.copied().unwrap_or(part));
        }
        Some(restored)
    }
}

/// A private-use character that is not in the text. Icon fonts use some of them, so none is safe
/// to assume.
fn unused_character(text: &str) -> Option<char> {
    let is_private = |c: &char| ('\u{E000}'..='\u{F8FF}').contains(c);
    let used: HashSet<char> = text.chars().filter(is_private).collect();
    ('\u{E000}'..='\u{F8FF}').find(|c| !used.contains(c))
}

/// The length of the Base64 after `before`. Within quotes it may be wrapped into lines; without
/// them, white space ends the attribute.
fn content_length(before: &str, content: &str) -> usize {
    let tail = before.len().saturating_sub(MAX_PREFIX_BYTES);
    let prefix = before
        .get(before.ceil_char_boundary(tail)..)
        .unwrap_or_default();
    let is_quoted = prefix
        .rfind("data:")
        .and_then(|start| prefix.get(..start))
        .is_some_and(|before| before.trim_ascii_end().ends_with(['"', '\'']));
    let is_content = |byte: u8| is_base64_digit(byte) || (is_quoted && byte.is_ascii_whitespace());
    let end = content.bytes().position(|byte| !is_content(byte));
    end.unwrap_or(content.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_content_is_swapped_and_restored() {
        let long = "ab/+".repeat(100);
        let html = format!("<img src=\"data:image/png;base64,{long}==\">;base64,ab <b>text</b>");
        let hoisted = Hoisted::new(&html);
        assert!(hoisted.html.len() < 100);
        assert_eq!(
            hoisted.restore(&hoisted.html).as_deref(),
            Some(html.as_str())
        );
        assert_eq!(hoisted.restore("plain"), None);

        // A character that is in the text already is not used.
        let icon = format!("\u{E000}0\u{E000}\u{E001};base64,{long}");
        let hoisted = Hoisted::new(&icon);
        assert_eq!(
            hoisted.html,
            "\u{E000}0\u{E000}\u{E001};base64,\u{E002}0\u{E002}"
        );
        assert_eq!(hoisted.restore(&hoisted.html), Some(icon));
    }

    #[test]
    fn only_quoted_content_can_be_wrapped() {
        let wrapped = "abcd/+gh\r\n".repeat(100);
        let quoted = format!("<img src=\"data:image/png;base64,{wrapped}==\" alt=x>");
        assert!(Hoisted::new(&quoted).html.ends_with("==\" alt=x>"));
        assert!(Hoisted::new(&quoted).html.len() < 100);
        let line = "a".repeat(300);
        let bare = format!("<img src=data:image/png;base64,{line} class=x>");
        assert!(Hoisted::new(&bare).html.ends_with(" class=x>"));
    }
}
