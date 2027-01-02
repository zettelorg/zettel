//! Writing text so that Markdown leaves it alone.

use std::borrow::Cow;

/// Where a piece of text stands.
#[derive(Debug, Clone, Copy)]
pub(super) struct Position {
    /// Nothing is before it on its line, so its first character could begin a block.
    pub(super) starts_line: bool,
    /// White space at this end would be dropped, or would keep a mark from working.
    pub(super) guard_start: bool,
    pub(super) guard_end: bool,
}

impl Position {
    /// Between two brackets.
    pub(super) const INSIDE: Self = Self {
        starts_line: false,
        guard_start: true,
        guard_end: true,
    };

    /// On a line of its own.
    pub(super) const ALONE: Self = Self {
        starts_line: true,
        ..Self::INSIDE
    };

    /// Whether the character between these two is at an end that needs it.
    fn is_guarded(self, before: Option<char>, after: Option<char>) -> bool {
        before.is_none() && self.guard_start || after.is_none() && self.guard_end
    }
}

pub(super) fn push_text(out: &mut String, text: &str, position: Position) {
    let mut before = None;
    // Whether all of the line so far is a number, which could be that of a list item.
    let mut is_number = position.starts_line;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let after = chars.peek().copied();
        // Two of them at the beginning of a paragraph are the sign of a formula.
        let begins_formula = before.is_none() && c == '$' && after.is_none_or(|c| c == '$');
        let starts_block =
            position.starts_line && (begins_formula || begins_block(before, c, is_number));
        match as_reference(c, (before, after), position) {
            Some(reference) => out.push_str(&reference),
            None => {
                if starts_block || means_something(before, c, after) {
                    out.push('\\');
                }
                out.push(c);
            }
        }
        is_number = is_number && c.is_ascii_digit();
        before = Some(c);
    }
}

/// A character that is written as HTML writes it, which every kind of Markdown reads as the character:
///
/// - White space at an end that would lose it, by its number.
/// - What begins HTML in text: `<`, which begins a tag, and a `&` that could begin the name of a character. A
///   backslash would do in CommonMark alone: the older kinds know none before these two, and `\<script>` is a
///   script there.
fn as_reference(
    c: char,
    (before, after): (Option<char>, Option<char>),
    position: Position,
) -> Option<Cow<'static, str>> {
    if c.is_whitespace() && position.is_guarded(before, after) {
        return Some(format!("&#{};", u32::from(c)).into());
    }
    match c {
        '<' => Some("&lt;".into()),
        // `&amp;`, or the beginning of one that ends in the next piece.
        '&' if after.is_none_or(|c| c == '#' || c.is_ascii_alphanumeric()) => Some("&amp;".into()),
        _ => None,
    }
}

/// `[`, `` ` ``, `*`, `_`, `~` and `|` could too, but are escaped everywhere, and `<` is never written.
fn begins_block(before: Option<char>, c: char, is_number: bool) -> bool {
    match before {
        None => matches!(c, '#' | '>' | '+' | '-' | '=' | ':'),
        Some(_) => is_number && matches!(c, '.' | ')'),
    }
}

fn means_something(before: Option<char>, c: char, after: Option<char>) -> bool {
    let in_word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    match c {
        '\\' | '`' | '*' | '[' | ']' | '~' | '|' => true,
        // Inside a word it is only itself.
        '_' => !(in_word(before) && in_word(after)),
        // An image, if a link comes next.
        '!' => after.is_none(),
        // The end of a heading can have some.
        '#' => before.is_none_or(char::is_whitespace),
        _ => false,
    }
}

pub(super) fn push_address(out: &mut String, address: &str) {
    for c in address.chars() {
        if matches!(c, '\\' | '<' | '>' | '(' | ')' | '&' | '|' | '`') {
            out.push('\\');
        }
        out.push(c);
    }
}

/// `in_table` is for a cell, where even code cannot have a bare `|`.
pub(super) fn push_code(out: &mut String, code: &str, in_table: bool) {
    let fence = "`".repeat(longest_run(code) + 1);
    let is_padded =
        code.starts_with(' ') && code.ends_with(' ') && !code.trim_matches(' ').is_empty();
    let pad = is_padded || code.starts_with('`') || code.ends_with('`');
    let pad = if pad { " " } else { "" };
    out.push_str(&fence);
    out.push_str(pad);
    if in_table {
        out.push_str(&code.replace('|', "\\|"));
    } else {
        out.push_str(code);
    }
    out.push_str(pad);
    out.push_str(&fence);
}

/// The most backticks in a row.
pub(super) fn longest_run(code: &str) -> usize {
    let runs = code.split(|c| c != '`').map(str::len);
    runs.max().unwrap_or(0)
}
