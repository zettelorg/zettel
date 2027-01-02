//! What is special about the Markdown of Notion, made into what any reader of Markdown knows.

use std::borrow::Cow;
use std::collections::HashMap;

use zettel_api::Icon as PageIcon;

/// The title of a page, which is the heading at its top, and what comes after it.
pub(super) fn without_title(text: &str) -> (Option<&str>, &str) {
    let text = text.trim_start_matches(['\u{FEFF}', '\n', '\r']);
    let (line, rest) = text.split_once('\n').unwrap_or((text, ""));
    match line.trim_end().strip_prefix('#') {
        Some(title) if title.is_empty() || title.starts_with(' ') => (Some(title.trim()), rest),
        _ => (None, text),
    }
}

/// A title without the signs that only Markdown has in it: `1\. Tea` is "1. Tea".
pub(super) fn plain_title(title: &str) -> String {
    let mut plain = String::with_capacity(title.len());
    let mut signs = title.chars().peekable();
    while let Some(c) = signs.next() {
        if c != '\\' || !signs.peek().is_some_and(char::is_ascii_punctuation) {
            plain.push(c);
        }
    }
    plain
}

/// What a text says, to compare it with the same in a table: without its white space, the signs that only Markdown has, and the way up
/// to the folder of a file, which is another one from each page.
fn words(text: &str) -> String {
    let text = plain_title(text).replace("../", "");
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// What a line says of a column, `Status: Done`: what the table has there, and what stands in the line. No column has a name longer
/// than `longest`.
fn property<'t, S: Copy>(
    line: &'t str,
    said: &HashMap<&str, S>,
    longest: usize,
) -> Option<(S, &'t str)> {
    // A name can have a colon in it, and a line as many as it likes.
    let ends = line.match_indices(':').map(|(at, _)| at);
    let mut ends = ends.take_while(|at| *at <= longest + 2);
    ends.find_map(|at| {
        let (name, value) = line.split_at(at);
        Some((*said.get(name.trim())?, value.strip_prefix(':')?.trim()))
    })
}

/// What the lines at the top of a row say of the columns of its database, each of which has a place.
pub(super) fn at_top(top: &str, columns: &HashMap<&str, usize>) -> Vec<(usize, String)> {
    let names = columns.keys().map(|name| name.len());
    let longest = names.max().unwrap_or_default();
    let mut said: Vec<(usize, String)> = Vec::new();
    for line in top.lines() {
        match (property(line, columns, longest), said.last_mut()) {
            (Some((column, value)), _) => said.push((column, plain_title(value))),
            // A further line of the value before it.
            (None, Some((_, value))) => {
                value.push('\n');
                value.push_str(&plain_title(line));
            }
            (None, None) => break,
        }
    }
    said
}

/// The text of a row without the lines at its top that say what it has in its database, `Status: Done`. Whatever the table does not
/// say as well stays: nothing may be gone because it looks like such a line.
pub(super) fn without_properties<'t>(text: &'t str, said: &HashMap<&str, &str>) -> Cow<'t, str> {
    let body = text.trim_start_matches(['\n', '\r']);
    let end = body.find("\n\n").or_else(|| body.find("\r\n\r\n"));
    let (top, rest) = body.split_at(end.unwrap_or(body.len()));
    let longest = said.keys().map(|name| name.len()).max().unwrap_or_default();
    // The words of the value before, and how much of them has come already: nothing is looked at twice.
    let (mut kept, mut before): (Vec<&str>, Option<(String, usize)>) = (Vec::new(), None);
    for line in top.lines() {
        let value = match property(line, said, longest) {
            Some((cell, value)) => {
                before = Some((words(cell), 0));
                value
            }
            // A further line of the value before it.
            None => line,
        };
        let Some((cell, come)) = &mut before else {
            return Cow::Borrowed(text);
        };
        let value = words(value);
        let is_next = cell
            .get(*come..)
            .is_some_and(|rest| rest.starts_with(&value));
        match is_next {
            true => *come += value.len(),
            false => kept.push(line),
        }
    }
    let has_any = before.is_some();
    match (has_any, kept.is_empty()) {
        (false, _) => Cow::Borrowed(text),
        (true, true) => Cow::Borrowed(rest),
        (true, false) => Cow::Owned(format!("{}{rest}", kept.join("\n"))),
    }
}

/// Whether a line begins or ends a block of code.
fn fence(line: &str) -> Option<&str> {
    let line = line.trim_start();
    let sign = ["```", "~~~"]
        .into_iter()
        .find(|sign| line.starts_with(sign))?;
    let length = line.len() - line.trim_start_matches(&sign[..1]).len();
    line.get(..length)
}

/// How callouts stand in Markdown that this server writes: see `zettel_doc::markdown`.
const CALLOUT: &str = "[!NOTE]\n";
const ICON: &str = "<!-- icon -->";

/// Notion writes a callout as an element of HTML, because Markdown has none. Here each becomes the one that Markdown has by now.
pub(super) fn with_callouts(text: &str) -> Cow<'_, str> {
    if !text.contains("<aside>") {
        return Cow::Borrowed(text);
    }
    let mut made = String::with_capacity(text.len() + text.len() / 8);
    let mut open: Vec<Open> = Vec::new();
    // Whether the icon of the last one is still to come.
    let (mut icon_comes, mut code): (bool, Option<&str>) = (false, None);
    for whole in text.split_inclusive('\n') {
        // What is indented in Markdown has spaces and tabs before it. Any wider space is a part of the text, and has more than one byte.
        let line = whole
            .trim_end_matches(['\r', '\n'])
            .trim_end_matches([' ', '\t']);
        let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
        if code.is_none() && line.trim() == "<aside>" && open.len() < MOST_NESTED {
            let (outer, signs) = open.last().map_or((0, ""), |it| (it.indent, &*it.signs));
            let signs = format!("{signs}{}> ", " ".repeat(indent.saturating_sub(outer)));
            made.push_str(&format!("{signs}{CALLOUT}"));
            open.push(Open { indent, signs });
            icon_comes = true;
            continue;
        }
        if code.is_none() && line.trim() == "</aside>" && open.pop().is_some() {
            icon_comes = false;
            continue;
        }
        match open.last() {
            Some(callout) => {
                let inside = line.get(indent.min(callout.indent)..).unwrap_or(line);
                match callout.line(inside, icon_comes) {
                    Some(line) => made.push_str(&line),
                    None => continue,
                }
                icon_comes = false;
            }
            None => made.push_str(whole),
        }
        code = match (code, fence(line)) {
            (None, fence) => fence,
            (Some(open), Some(end)) if end.starts_with(open) => None,
            (open, _) => open,
        };
    }
    Cow::Owned(made)
}

/// A callout that has begun.
struct Open {
    /// How far to the right it is, and so is every line in it.
    indent: usize,
    /// What stands before each of its lines.
    signs: String,
}

impl Open {
    /// A line in it, as it is in Markdown. `None` if the icon is still to come, and it is nothing that anybody would see.
    fn line(&self, inside: &str, icon_comes: bool) -> Option<String> {
        let signs = &self.signs;
        match icon_comes.then(|| icon(inside)) {
            Some(Icon::Blank) => None,
            Some(Icon::Sign(sign, rest)) => Some(format!("{signs}{sign}{ICON} {rest}\n")),
            Some(Icon::None) | None => Some(format!("{signs}{inside}\n")),
        }
    }
}

/// Deeper than people nest callouts.
const MOST_NESTED: usize = 10;

enum Icon<'l> {
    /// The sign that the callout begins with, and the text after it.
    Sign(&'l str, &'l str),
    /// Nothing that anybody would see: an empty line, or a picture of Notion's own.
    Blank,
    None,
}

fn icon(line: &str) -> Icon<'_> {
    let text = line.trim();
    let is_alone = text.find('>') == text.len().checked_sub(1);
    let is_own = text.starts_with("<img ") && is_alone && text.contains("notion.so/icons/");
    if text.is_empty() || is_own {
        return Icon::Blank;
    }
    let (first, rest) = text.split_once(' ').unwrap_or((text, ""));
    let is_sign = first.chars().count() <= 10
        && !first.contains(|c: char| c.is_ascii_punctuation() || c.is_alphabetic())
        && first.contains(|c: char| c >= '\u{2000}')
        && PageIcon::try_from(first.to_owned()).is_ok();
    match is_sign {
        true => Icon::Sign(first, rest),
        false => Icon::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_is_the_first_heading() {
        assert_eq!(without_title("\u{FEFF}# Tea\n\nx"), (Some("Tea"), "\nx"));
        assert_eq!(without_title("# \n\nx"), (Some(""), "\nx"));
        assert_eq!(without_title("#tag\n"), (None, "#tag\n"));
        assert_eq!(without_title("## Tea"), (None, "## Tea"));
        assert_eq!(plain_title(r"1\. Tea \\ \*b\* \n"), r"1. Tea \ *b* \n");
    }

    #[test]
    fn only_what_the_table_says_goes_from_the_top() {
        let said = HashMap::from([
            ("Status", "Done"),
            ("Note: old", "one\ntwo"),
            ("Place", "Inn (Places/Inn%200.md)"),
        ]);
        let of = |text: &str| without_properties(text, &said).into_owned();
        let all =
            "\nStatus: Done\nNote: old: one\ntwo\nPlace: Inn (Places/Inn%200.md)\n\nText: a\n";
        assert_eq!(of(all), "\n\nText: a\n");
        assert_eq!(of("Status: Done\nStatus: well\n\nx"), "Status: well\n\nx");
        for kept in [
            "Text: a\n\nStatus: Done",
            "Dear all\nStatus: Done",
            "",
            "Status",
        ] {
            assert_eq!(of(kept), kept);
        }
    }

    #[test]
    fn a_callout_is_one_in_markdown() {
        let text = "a\n\n<aside>\n💡 Tea is **good**\n\n- x\n</aside>\n\nb\n";
        let made = "a\n\n> [!NOTE]\n> 💡<!-- icon --> Tea is **good**\n> \n> - x\n\nb\n";
        assert_eq!(with_callouts(text), made);
        let own = "<aside>\n<img src=\"https://www.notion.so/icons/x.svg\" width=\"40px\" />\n\nA\n\n</aside>";
        assert_eq!(with_callouts(own), "> [!NOTE]\n> A\n> \n");
        let listed = "- a\n    \n    <aside>\n    b\n    </aside>\n";
        assert_eq!(with_callouts(listed), "- a\n    \n    > [!NOTE]\n    > b\n");
        // A space can be wider than one byte, and is no indentation then.
        let wide = "- a\n    <aside>\n    b\n\u{3000}\u{3000}c\n  \u{a0}d\n    </aside>\n";
        assert_eq!(
            with_callouts(wide),
            "- a\n    > [!NOTE]\n    > b\n    > \u{3000}\u{3000}c\n    > \u{a0}d\n"
        );
        let pictured =
            "<aside>\n<img src=\"https://www.notion.so/icons/x.svg\"/> A <b>b</b>\n</aside>";
        assert_eq!(
            with_callouts(pictured),
            "> [!NOTE]\n> <img src=\"https://www.notion.so/icons/x.svg\"/> A <b>b</b>\n"
        );
        for kept in ["```\n<aside>\n```\n", "<aside class=x>\n"] {
            assert_eq!(with_callouts(kept), kept);
        }
        assert_eq!(
            with_callouts("<aside>\n```\n</aside>\n```\n</aside>\n"),
            "> [!NOTE]\n> ```\n> </aside>\n> ```\n"
        );
    }
}
