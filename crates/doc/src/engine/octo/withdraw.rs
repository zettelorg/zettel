//! Takes back text that the engine has written.

use std::ops::Range;

use y_octo::{TextInsert, Value, XMLText};

use super::read::{id_of, own_id};
use super::{OctoEngine, merged, sound};
use crate::engine::error::{ApplyError, Fault};
use crate::engine::ranges::{contains, union, within};
use crate::engine::update::utf16_len;
use crate::engine::written::Written;
use crate::engine::{Applied, DocEngine as _};

impl OctoEngine {
    pub(super) fn take_back(
        &mut self,
        written: &Written,
        letters: &[Range<u64>],
    ) -> Result<Option<Vec<u8>>, Fault> {
        self.check_usable()?;
        let client = written.client.get();
        let letters = union(letters.iter().map(|range| (client, range.clone())));
        let letters = letters.get(&client).map(Vec::as_slice).unwrap_or_default();
        let letters = within(letters, &written.letters);
        // The update that wrote it can have been left out.
        if letters.is_empty() || !self.clocks.has(written.element()) {
            return Ok(None);
        }
        let is_all = sound(|| Ok(self.has_only(written, &letters)))?;
        let update = written.deletion(&letters, is_all);
        match self.apply_update(&update, written.client) {
            Ok(Applied::Changed { cleanup, .. }) => {
                merged(std::iter::once(update).chain(cleanup).collect())
            }
            Ok(Applied::Unchanged { .. }) | Err(ApplyError::Refused(_)) => Ok(None),
            Err(ApplyError::Fault(fault)) => Err(fault),
        }
    }

    /// Whether the element would be empty without these letters.
    fn has_only(&self, written: &Written, letters: &[Range<u64>]) -> bool {
        let element = Some(written.element());
        let mut children = self.root.iter();
        let Some(element) = children.find(|child| id_of(child) == element) else {
            return false;
        };
        let texts = element.to_xml_element();
        let mut texts = texts.iter().flat_map(|element| element.iter());
        texts.all(|child| {
            let Some(text) = Value::to_xml_text(&child) else {
                return false;
            };
            is_among(&text, written.client.get(), letters)
        })
    }
}

fn is_among(text: &XMLText, client: u64, letters: &[Range<u64>]) -> bool {
    let Ok(runs) = text.identity_runs() else {
        return false;
    };
    runs.iter().all(|run| {
        let TextInsert::Text(text) = &run.insert else {
            return false;
        };
        let first = own_id(run.id);
        let clocks = first.clock..first.clock + utf16_len(text);
        first.client == client
            && contains(letters, clocks.start)
            && within(letters, &clocks) == [clocks]
    })
}
