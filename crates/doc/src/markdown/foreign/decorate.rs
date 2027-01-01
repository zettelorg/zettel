//! What Obsidian has in a line of text, and no Markdown: `==highlights==`, and at its end the `^name` of a block.

use zettel_api::{Block, BlockColor, BlockContent, Inline, Mark};

use crate::blocks::{Line, lines_mut};

const SIGN: &str = "==";

const HIGHLIGHT: Mark = Mark::Color {
    text: None,
    background: Some(BlockColor::Amber),
};

/// Highlights what is highlighted, and takes the names of blocks away. Returns how many of those there were.
pub(super) fn all(blocks: &mut Vec<Block>) -> usize {
    let mut names = 0;
    blocks.retain_mut(|block| {
        if matches!(
            block.content,
            BlockContent::Code { .. } | BlockContent::Html { .. }
        ) {
            return true;
        }
        let had = names;
        for line in lines_mut(&mut block.content) {
            names += usize::from(forget_name(line));
            highlight(line);
        }
        // The name of a list or a table stands in a paragraph of its own.
        let is_empty =
            matches!(&block.content, BlockContent::Paragraph { text } if text.is_empty());
        names == had || !is_empty
    });
    names
}

fn is_code(marks: &[Mark]) -> bool {
    marks.contains(&Mark::Code)
}

/// Takes a `^name` off the end of a line.
fn forget_name(line: &mut Vec<Inline>) -> bool {
    let Some(Inline::Text { text, marks }) = line.last_mut() else {
        return false;
    };
    let Some((before, name)) = text.rsplit_once('^').filter(|_| !is_code(marks)) else {
        return false;
    };
    let is_name = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !is_name || !(before.is_empty() || before.ends_with(char::is_whitespace)) {
        return false;
    }
    let end = before.trim_end().len();
    text.truncate(end);
    while let Some(last) = line.last() {
        match last {
            Inline::Text { text, .. } if text.is_empty() => {}
            Inline::LineBreak => {}
            Inline::Text { .. } | Inline::Mention { .. } | Inline::PageLink { .. } => break,
        }
        line.pop();
    }
    true
}

/// A sign in a line: in which piece, and where in it.
type Place = (usize, usize);

/// The signs that begin and end a highlight, each pair after the one before.
fn pairs(line: &[Inline]) -> Vec<(Place, Place)> {
    let mut pairs = Vec::new();
    let mut open: Option<Place> = None;
    for (piece, inline) in line.iter().enumerate() {
        let Inline::Text { text, marks } = inline else {
            continue;
        };
        if is_code(marks) {
            continue;
        }
        for (at, _) in text.match_indices(SIGN) {
            let (before, rest) = text.split_at(at);
            let after = rest.get(SIGN.len()..).unwrap_or_default();
            // Three of them are none, as in a program.
            if before.ends_with('=') || after.starts_with('=') {
                continue;
            }
            let begins = !after.starts_with(char::is_whitespace);
            let ends = !before.ends_with(char::is_whitespace);
            match open {
                Some(from) if ends && from.0 <= piece && (from.0, from.1 + 2) != (piece, at) => {
                    pairs.push((from, (piece, at)));
                    open = None;
                }
                None | Some(_) if begins => open = Some((piece, at)),
                None | Some(_) => {}
            }
        }
    }
    pairs
}

fn highlight(line: &mut Vec<Inline>) {
    let pairs = pairs(line);
    if pairs.is_empty() {
        return;
    }
    let mut signs = pairs
        .into_iter()
        .flat_map(|(from, to)| [from, to])
        .peekable();
    let mut is_open = false;
    let mut found = Line::default();
    for (piece, inline) in std::mem::take(line).into_iter().enumerate() {
        let Inline::Text { text, mut marks } = inline else {
            found.push(inline);
            continue;
        };
        let mut end = 0;
        while let Some((_, at)) = signs.next_if(|(of, _)| *of == piece) {
            push(&mut found, text.get(end..at), &mut marks, is_open);
            is_open = !is_open;
            end = at + SIGN.len();
        }
        push(&mut found, text.get(end..), &mut marks, is_open);
    }
    *line = found.finish();
}

fn push(line: &mut Line, text: Option<&str>, marks: &mut Vec<Mark>, is_highlighted: bool) {
    marks.retain(|mark| *mark != HIGHLIGHT);
    if is_highlighted {
        marks.push(HIGHLIGHT);
    }
    line.push_text(text.unwrap_or_default(), marks);
}
