//! Cutting a line that is longer than a piece.

use unicode_segmentation::UnicodeSegmentation as _;

/// How much of a page is in one piece, by [`weight`].
pub(crate) const PIECE: usize = 900;
/// How much of a title or of a heading stands in front of each piece.
pub(crate) const CONTEXT: usize = 200;

/// The end of a line, which a model reads like a word, and what follows begins a new one.
const LINE_END: usize = 2;

/// How much a line counts, with its end. A character counts once, and twice if it takes a model about as many steps as a
/// short word: a digit, a sign such as `/`, the points of Hebrew, and whatever is behind the alphabets of Europe and the
/// Middle East (N'Ko, Chinese, Thai, emoji and so on). So a piece in Japanese or a table of numbers is about as long as what
/// a model reads at once. Where this is wrong the model says so, and the piece is divided: see [`Said`](crate::Said).
pub(crate) fn weight(line: &str) -> usize {
    LINE_END + line.chars().map(weight_of).sum::<usize>()
}

fn weight_of(c: char) -> usize {
    if c.is_ascii_digit()
        || c.is_ascii_punctuation()
        || matches!(c, '\u{591}'..='\u{5c7}')
        || c >= '\u{700}'
    {
        2
    } else {
        1
    }
}

/// The beginning of a line that has room, and the rest. Cut after a sentence if there is one, or else between two
/// words, or else between two characters.
pub(crate) fn split(line: &str, room: usize) -> (&str, &str) {
    let Some(end) = end_of_room(line, room) else {
        return (line, "");
    };
    let cut = after_sentence(line, end)
        .or_else(|| after_word(line, end))
        .unwrap_or_else(|| after_character(line, end));
    let (first, rest) = line.split_at(cut);
    (first.trim_end(), rest.trim_start())
}

/// Two parts of about the same length: cut at the end of a line if one is near the middle, or else as [`split`] does. `None`
/// for a text of one character.
pub(crate) fn split_in_half(text: &str) -> Option<(&str, &str)> {
    let middle = text.len() / 2;
    let line = text.floor_char_boundary(middle + least(text.len()));
    let line = text[..line]
        .rfind('\n')
        .filter(|at| *at > least(text.len()));
    let (first, rest) = match line {
        Some(at) => (text[..at].trim_end(), text[at..].trim_start()),
        None => split(text, text.chars().map(weight_of).sum::<usize>() / 2),
    };
    (!first.is_empty() && !rest.is_empty()).then_some((first, rest))
}

/// Where the room ends, and nothing if the line ends before it. There is room for one character at least.
fn end_of_room(line: &str, room: usize) -> Option<usize> {
    let mut taken = 0;
    line.char_indices().find_map(|(at, c)| {
        taken += weight_of(c);
        (taken > room && at > 0).then_some(at)
    })
}

/// A cut before this would leave a piece that says little.
fn least(end: usize) -> usize {
    end / 4
}

fn after_sentence(line: &str, end: usize) -> Option<usize> {
    let mut last = line[..end].char_indices().rev();
    let cut = last.find_map(|(at, c)| {
        let after = at + c.len_utf8();
        let ends = match c {
            '。' | '！' | '？' | '।' => true,
            '.' | '!' | '?' | '…' => line[after..].starts_with(char::is_whitespace),
            _ => false,
        };
        ends.then_some(after)
    });
    cut.filter(|cut| *cut > least(end))
}

fn after_word(line: &str, end: usize) -> Option<usize> {
    let cut = line[..end].rfind(char::is_whitespace);
    cut.filter(|cut| *cut > least(end))
}

/// The end, or a little before it if a character that a reader sees would be cut in two there.
fn after_character(line: &str, end: usize) -> usize {
    let next = line[end..].chars().next().map_or(0, char::len_utf8);
    let mut last = line[..end + next].grapheme_indices(true).rev();
    last.next()
        .map(|(at, _)| at)
        .filter(|at| *at > least(end))
        .unwrap_or(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_cut_where_a_reader_would_cut_it() {
        let cases = [
            ("Short.", 20, "Short.", ""),
            ("One two. Three four", 15, "One two.", "Three four"),
            ("One two three four", 15, "One two three", "four"),
            // A sentence that ends too early says little.
            ("A. bcdefgh ijklmnop", 15, "A. bcdefgh", "ijklmnop"),
            // A dot inside of a word ends nothing.
            ("version 1.2.3beta", 14, "version", "1.2.3beta"),
            ("東京。大阪。京都", 10, "東京。", "大阪。京都"),
            ("abcdefghijkl", 5, "abcde", "fghijkl"),
            // One flag is two characters, and a family is seven.
            ("aaaa🇩🇪bb", 6, "aaaa", "🇩🇪bb"),
            ("aaaa👩‍👩‍👧bb", 9, "aaaa", "👩‍👩‍👧bb"),
            ("aaaae\u{301}b", 5, "aaaa", "e\u{301}b"),
        ];
        for (line, room, first, rest) in cases {
            assert_eq!(split(line, room), (first, rest), "{line}");
        }
    }

    #[test]
    fn a_cut_always_gets_further() {
        let marks = format!("a{}", "\u{301}".repeat(50));
        for line in [marks.as_str(), "👩‍👩‍👧‍👦👩‍👩‍👧‍👦", "日本", "12"]
        {
            let mut rest = line;
            while !rest.is_empty() {
                let (first, next) = split(rest, 1);
                assert!(!first.is_empty(), "{line}");
                rest = next;
            }
        }
    }
}
