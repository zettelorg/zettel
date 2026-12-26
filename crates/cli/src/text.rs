//! Text that may be written out. Names and titles come from other people, and a terminal obeys some
//! characters instead of showing them. What goes into a file is shown on a terminal later, so
//! everything passes here, wherever it goes.

use std::fmt::Write as _;

/// How every API token begins.
const TOKEN: &str = "ztl_pat_";

/// Text without anything that a terminal obeys or that nobody can see. Only this can be written out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Clean(String);

impl Clean {
    /// Keeps line breaks and tabs.
    pub(crate) fn lines(raw: &str) -> Self {
        let kept = |c: &char| matches!(c, '\n' | '\t') || !is_hidden(*c);
        Self(raw.chars().filter(kept).collect())
    }

    /// Puts everything on one line, so that a value cannot look like the next one.
    pub(crate) fn line(raw: &str) -> Self {
        let spaced = raw.replace(['\n', '\r', '\t', '\u{85}', '\u{2028}', '\u{2029}'], " ");
        Self::lines(spaced.trim())
    }

    /// A valid JSON document on one line. Nothing is lost: what cannot be shown is written as `\uXXXX`,
    /// which reads as the same character.
    pub(crate) fn json(document: &str) -> Self {
        let mut line = String::with_capacity(document.len());
        for c in document.chars() {
            match c {
                // Only between two tokens. In a string JSON does not allow them.
                '\n' | '\r' | '\t' => {}
                hidden if is_hidden(hidden) => escape(hidden, &mut line),
                shown => line.push(shown),
            }
        }
        Self(line)
    }

    /// Puts `ztl_pat_…` in the place of every API token. For messages: somebody may have written one where
    /// it does not belong, and the message about that repeats it.
    pub(crate) fn without_tokens(self) -> Self {
        let mut parts = self.0.split(TOKEN);
        let mut text = parts.next().unwrap_or_default().to_owned();
        for part in parts {
            text.push_str(TOKEN);
            let rest = part.trim_start_matches(|c: char| c.is_ascii_alphanumeric());
            text.push_str(if rest.len() == part.len() { "" } else { "…" });
            text.push_str(rest);
        }
        Self(text)
    }

    /// At most this many characters. For what a server says, which could be of any length.
    pub(crate) fn cut(self, max: usize) -> Self {
        match self.0.char_indices().nth(max) {
            Some((end, _)) => Self(format!("{}…", &self.0[..end])),
            None => self,
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

fn escape(c: char, line: &mut String) {
    for unit in c.encode_utf16(&mut [0; 2]) {
        // Writing to a string cannot fail.
        let _ = write!(line, "\\u{unit:04x}");
    }
}

/// Control characters, what changes the direction of the text around it, and what shows nothing.
/// Joiners and variation selectors stay: emoji and several scripts are written with them.
fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{ad}'
                | '\u{34f}'
                | '\u{61c}'
                | '\u{115f}'..='\u{1160}'
                | '\u{17b4}'..='\u{17b5}'
                | '\u{180e}'
                | '\u{200b}'
                | '\u{200e}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{3164}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff0}'..='\u{fffb}'
                | '\u{1bca0}'..='\u{1bca3}'
                | '\u{1d173}'..='\u{1d17a}'
                | '\u{e0000}'..='\u{e0fff}'
        )
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// Escape, its one-character form, delete, an override of the direction, a tag, a zero-width space.
    const HOSTILE: &str = "\u{1b}[2J\u{9b}2J\u{7f}\u{202e}\u{e0041}\u{200b}";

    #[test]
    fn what_a_terminal_obeys_is_gone() {
        let text = Clean::lines(&format!("Fam{HOSTILE}ily\n\tof\r\u{7} four"));
        assert_eq!(text.as_str(), "Fam[2J2Jily\n\tof four");
    }

    #[test]
    fn a_line_is_one_line() {
        let text = Clean::line("a\nrole: owner\r\nb\u{2028}c\n");
        assert_eq!(text.as_str(), "a role: owner  b c");
    }

    #[test]
    fn a_message_has_no_token_and_an_end() {
        let clean = |text: &str| Clean::line(text).without_tokens().0;
        assert_eq!(
            clean("a \"ztl_pat_01ab9\", ztl_pat_ff"),
            "a \"ztl_pat_…\", ztl_pat_…"
        );
        assert_eq!(
            clean("it begins with ztl_pat_ and"),
            "it begins with ztl_pat_ and"
        );
        assert_eq!(Clean::line("äbc").cut(3).0, "äbc");
        assert_eq!(Clean::line("äbcd").cut(3).0, "äbc…");
    }

    #[test]
    fn what_people_write_with_stays() {
        for kept in ["👨‍👩‍👧", "❤️", "می‌خواهم", "Ünï", "日本語", "-"]
        {
            assert_eq!(Clean::line(kept).as_str(), kept);
            assert_eq!(
                Clean::json(&format!("\"{kept}\"")).as_str(),
                format!("\"{kept}\"")
            );
        }
    }

    #[test]
    fn json_reads_as_the_same_value() {
        let value = json!({ "name": format!("a{HOSTILE}\n\"b\\"), "ids": [1, null] });
        let pretty = serde_json::to_string_pretty(&value).unwrap();
        let line = Clean::json(&pretty);
        assert_eq!(serde_json::from_str::<Value>(line.as_str()).unwrap(), value);
        assert!(!line.as_str().chars().any(is_hidden), "{line:?}");
        assert!(line.as_str().contains("\\u202e") && line.as_str().contains("\\udb40\\udc41"));
    }
}
