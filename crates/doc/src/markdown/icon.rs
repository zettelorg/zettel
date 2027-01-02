//! The icon of a callout in Markdown.

use zettel_api::Icon;

use super::ICON;
use super::inline::Piece;

/// Takes the icon off the beginning of a callout's text.
pub(super) fn take_icon(pieces: &mut Vec<Piece<'_>>) -> Option<Icon> {
    let mut icon = String::new();
    let mut end = 0_usize;
    for piece in pieces.iter() {
        end += 1;
        match piece {
            Piece::Text(text) => icon.push_str(text),
            Piece::Html(html) if **html == *ICON => break,
            Piece::Html(_)
            | Piece::Code(_)
            | Piece::Formula(_)
            | Piece::LineBreak
            | Piece::Begin(_)
            | Piece::End(_)
            | Piece::OpenLink(_)
            | Piece::CloseLink => return None,
        }
    }
    if !matches!(pieces.get(end.checked_sub(1)?), Some(Piece::Html(_))) {
        return None;
    }
    let icon = Icon::try_from(icon).ok()?;
    pieces.drain(..end);
    if let Some(Piece::Text(text)) = pieces.first_mut()
        && let Some(rest) = text.strip_prefix(' ')
    {
        *text = rest.to_owned().into();
    }
    Some(icon)
}
