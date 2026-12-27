//! Cutting texts to a length.

/// The first `max_chars` characters of a text, if it has more than that.
pub(crate) fn cut(text: &str, max_chars: usize) -> Option<&str> {
    let (end, _) = text.char_indices().nth(max_chars)?;
    text.get(..end)
}

/// Longest text quoted from a note in a report, in characters.
const MAX_QUOTE_CHARS: usize = 200;

/// `text`, cut to a length fit for a report.
pub(crate) fn shorten(text: &str) -> String {
    cut(text, MAX_QUOTE_CHARS).map_or_else(|| text.to_owned(), |start| format!("{start}…"))
}
