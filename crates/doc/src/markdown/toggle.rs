//! The HTML that stands for a toggle.

/// The end of a toggle, on a line of its own.
pub(super) const END: &str = "</details>";

/// The Markdown of the text of a toggle and what comes after it, if `html` begins with one:
/// `<details>` and `<summary>…</summary>`, in one line or in two.
pub(super) fn begin(html: &str) -> Option<(&str, &str)> {
    let html = html.trim_start_matches([' ', '\t']);
    let html = html.strip_prefix("<details>")?;
    let html = html.trim_start_matches([' ', '\t', '\r', '\n']);
    let (line, after) = split_line(html.strip_prefix("<summary>")?);
    let summary = line.trim_end().strip_suffix("</summary>")?;
    Some((summary, after))
}

/// The first line without its end, and the others.
pub(super) fn split_line(text: &str) -> (&str, &str) {
    text.split_once('\n').unwrap_or((text, ""))
}
