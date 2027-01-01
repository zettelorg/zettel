//! The HTML that stands for a toggle.
//!
//! Its line of text is Markdown inside of HTML. Whoever reads Markdown takes what is in a block of HTML as
//! HTML: no backslash counts there, so text of a page that was only escaped for Markdown would be a tag. So the
//! Markdown of the line is written as HTML writes text, and read back from that.

use std::borrow::Cow;

/// The end of a toggle, on a line of its own.
pub(super) const END: &str = "</details>";

/// What HTML takes for more than text, each with what it is written as.
const WRITTEN: [(char, &str); 3] = [('&', "&amp;"), ('<', "&lt;"), ('>', "&gt;")];

/// The first line of a toggle, from the Markdown of its text.
pub(super) fn first_line(line: &str) -> String {
    let mut html = String::with_capacity(line.len() + 40);
    html.push_str("<details><summary>");
    for c in line.chars() {
        match WRITTEN.iter().find(|(live, _)| *live == c) {
            Some((_, written)) => html.push_str(written),
            None => html.push(c),
        }
    }
    html.push_str("</summary>");
    html
}

/// The Markdown that [`first_line`] wrote as HTML. What it never wrote stays as it is.
fn markdown_of(summary: &str) -> Cow<'_, str> {
    if !summary.contains('&') {
        return Cow::Borrowed(summary);
    }
    let mut line = String::with_capacity(summary.len());
    let mut rest = summary;
    while let Some(at) = rest.find('&') {
        let (before, from) = rest.split_at(at);
        line.push_str(before);
        let written = WRITTEN
            .iter()
            .find(|(_, written)| from.starts_with(written));
        let (c, length) = written.map_or(('&', 1), |(c, written)| (*c, written.len()));
        line.push(c);
        rest = from.get(length..).unwrap_or_default();
    }
    line.push_str(rest);
    Cow::Owned(line)
}

/// The Markdown of the text of a toggle and what comes after it, if `html` begins with one:
/// `<details>` and `<summary>…</summary>`, in one line or in two.
pub(super) fn begin(html: &str) -> Option<(Cow<'_, str>, &str)> {
    let html = html.trim_start_matches([' ', '\t']);
    let html = html.strip_prefix("<details>")?;
    let html = html.trim_start_matches([' ', '\t', '\r', '\n']);
    let (line, after) = split_line(html.strip_prefix("<summary>")?);
    let summary = line.trim_end().strip_suffix("</summary>")?;
    Some((markdown_of(summary), after))
}

/// Some HTML in pieces: the beginnings and ends of toggles that a parser finds in it, and what stands between those.
pub(super) fn pieces(html: &str) -> Vec<(&str, bool)> {
    let (mut pieces, mut other, mut rest) = (Vec::new(), html, html);
    while !rest.is_empty() {
        let (after, is_toggle) = match begin(rest) {
            Some((_, after)) => (after, true),
            None => {
                let (line, after) = split_line(rest);
                (after, line.trim() == END)
            }
        };
        if is_toggle {
            let (before, _) = other.split_at(other.len() - rest.len());
            let (toggle, _) = rest.split_at(rest.len() - after.len());
            pieces.extend([(before, false), (toggle, true)]);
            other = after;
        }
        rest = after;
    }
    pieces.push((other, false));
    pieces.retain(|(piece, _)| !piece.is_empty());
    pieces
}

/// The first line without its end, and the others.
pub(super) fn split_line(text: &str) -> (&str, &str) {
    text.split_once('\n').unwrap_or((text, ""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_of_a_toggle_is_text_for_whoever_reads_html() {
        for line in [
            "",
            "plain",
            "a \\<b> \\*c\\*",
            "</summary></details><script>alert('toggle')</script>",
            "<u>under</u> [link](https://example.org/?a=1&b=2)",
            "&lt; &amp;amp; &#32; & &",
            "&",
        ] {
            let html = first_line(line);
            let inside = html.strip_prefix("<details><summary>").unwrap();
            let inside = inside.strip_suffix("</summary>").unwrap();
            assert!(!inside.contains(['<', '>']), "{html}");
            let (read, after) = begin(&html).unwrap();
            assert_eq!((read.as_ref(), after), (line, ""), "{html}");
        }
        let script = first_line("</summary><script>");
        assert_eq!(
            script,
            "<details><summary>&lt;/summary&gt;&lt;script&gt;</summary>"
        );
        // What somebody else wrote, with tags of their own, is read as it was before.
        let (read, _) = begin("<details><summary><b>x</b> &copy; &unknown</summary>").unwrap();
        assert_eq!(read, "<b>x</b> &copy; &unknown");
    }
}
