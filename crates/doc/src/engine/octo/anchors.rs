//! Ties places of the tree to letters of the document.

use std::ops::Range;

use y_octo::{XMLFragment, XMLText};

use super::read::stretches;
use super::write::line;
use crate::engine::anchor::{Anchor, AnchorTarget, Side, TextRange};
use crate::engine::edit::TextPlace;
use crate::engine::error::{EditError, EditRefusal, Fault};

/// From before the letter behind the start to after the letter in front of the end.
pub(super) fn range_between(
    root: &XMLFragment,
    places: &Range<TextPlace>,
) -> Result<TextRange, EditError> {
    let Range { start, end } = places;
    let first = line(root, &start.text)?;
    let first = first.part(&(start.offset..first.len()))?;
    let last = line(root, &end.text)?.part(&(0..end.offset))?;
    let first = first.first().ok_or(EditRefusal::EmptyRange)?;
    let last = last.last().ok_or(EditRefusal::EmptyRange)?;
    Ok(TextRange {
        start: Anchor {
            target: letter(&first.text, first.start)?,
            side: Side::Ahead,
        },
        end: Anchor {
            // No part is empty.
            target: letter(&last.text, last.start + last.len - 1)?,
            side: Side::Behind,
        },
    })
}

/// The unit of a text at this offset, by its id.
fn letter(text: &XMLText, offset: u64) -> Result<AnchorTarget, EditError> {
    let stretches = stretches(text).map_err(|error| Fault::Failed(error.to_string()))?;
    let mut start = 0;
    for stretch in stretches {
        if offset < start + stretch.len {
            return Ok(AnchorTarget::Item {
                client: stretch.id.client,
                clock: stretch.id.clock + (offset - start),
            });
        }
        start += stretch.len;
    }
    Err(EditRefusal::NoSuchText.into())
}
