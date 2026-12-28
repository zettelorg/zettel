//! The metadata of single notes as text, from a second look at it.

use std::collections::HashMap;
use std::io::Read;

use super::stream::{self, Broken, Go};
use super::{MetaError, Note};

/// The metadata of these notes, in their order, without what is below each of them. It reads no further than it has to.
pub(super) fn read(from: &mut dyn Read, notes: &[Note]) -> Result<Vec<String>, Broken> {
    let wanted = notes.iter().map(|note| usize::try_from(note.entry));
    let wanted = wanted
        .zip(0..)
        .filter_map(|(entry, place)| Some((entry.ok()?, place)));
    let wanted: HashMap<usize, usize> = wanted.collect();
    let mut found = vec![String::new(); notes.len()];
    let mut missing = wanted.len();
    if missing == 0 {
        return Ok(found);
    }
    stream::read(from, usize::MAX, &mut |entry| {
        let place = wanted.get(&entry.number);
        if let Some(place) = place.and_then(|place| found.get_mut(*place)) {
            *place = entry.json;
            missing -= 1;
        }
        Ok(match missing {
            0 => Go::Stop,
            _more => Go::On,
        })
    })?;
    match missing {
        0 => Ok(found),
        _some => Err(MetaError::NotAnExport.into()),
    }
}
