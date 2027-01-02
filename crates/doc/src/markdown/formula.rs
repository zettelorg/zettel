//! Formulas in a line of Markdown: code between two `$`, as GitHub and GitLab write them.
//!
//! A `$` alone means nothing here, so a text about money is a text. Where code that is none of these would stand between
//! two of them, a [`SEPARATOR`](super::SEPARATOR) keeps the first away from it.

use pulldown_cmark::CowStr;

use super::inline::Piece;

/// What stands before and behind the code.
pub(super) const FORMULA: char = '$';

/// The language of a block of code that is a formula.
pub(super) const MATH: &str = "math";

/// The pieces of a line, with each formula as one.
pub(super) fn formulas(pieces: Vec<Piece<'_>>) -> Vec<Piece<'_>> {
    let mut read = Vec::with_capacity(pieces.len());
    let mut rest = pieces.into_iter().peekable();
    while let Some(piece) = rest.next() {
        let Piece::Code(code) = piece else {
            read.push(piece);
            continue;
        };
        let begins = matches!(read.last(), Some(Piece::Text(text)) if text.ends_with(FORMULA));
        let ends = matches!(rest.peek(), Some(Piece::Text(text)) if text.starts_with(FORMULA));
        if !(begins && ends) {
            read.push(Piece::Code(code));
            continue;
        }
        if let Some(Piece::Text(text)) = read.last_mut() {
            *text = text
                .strip_suffix(FORMULA)
                .unwrap_or_default()
                .to_owned()
                .into();
        }
        read.push(Piece::Formula(code));
        if let Some(Piece::Text(text)) = rest.peek_mut() {
            *text = text
                .strip_prefix(FORMULA)
                .unwrap_or_default()
                .to_owned()
                .into();
        }
    }
    read.retain(|piece| !is_empty(piece));
    read
}

/// The source of a formula between two `$` that another reader has taken out. Where it is written as here, there is code in it: as many
/// backticks at both ends, and a space beside them if the source itself ends with one.
pub(super) fn without_code(formula: CowStr<'_>) -> CowStr<'_> {
    let signs = formula.len() - formula.trim_start_matches('`').len();
    let (begin, end) = (signs, formula.len().saturating_sub(signs));
    let inside = formula.get(begin..end).filter(|_| signs > 0);
    let is_code =
        |inside: &&str| formula.ends_with(&"`".repeat(signs)) && !inside.trim().is_empty();
    let Some(inside) = inside.filter(is_code) else {
        return formula;
    };
    let plain = inside.strip_prefix(' ').and_then(|it| it.strip_suffix(' '));
    plain.unwrap_or(inside).to_owned().into()
}

/// The text before a formula at the beginning of a line, for one.
fn is_empty(piece: &Piece<'_>) -> bool {
    matches!(piece, Piece::Text(text) if text.is_empty())
}
