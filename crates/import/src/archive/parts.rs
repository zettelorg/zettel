//! Finding out whether an archive is only the parts of one.

use std::io::{Read, Seek};

use zip::read::Config;
use zip::unstable::read::ZipIterable;

use super::ArchiveError;
use super::entry::Entry;
use super::part::Part;
use crate::limits::Limits;
use crate::vault::is_hidden;

/// The most parts of an archive. Notion makes one for each few GiB.
const MOST_PARTS: usize = 200;

/// The archives in an archive that has nothing else in it, and otherwise itself. What is in those is no part any more, whatever it
/// is: somebody can have a ZIP on a page.
pub(super) fn of<R: Read + Seek>(
    reader: &mut R,
    limits: &Limits,
) -> Result<Vec<Part>, ArchiveError> {
    let whole = || Ok(vec![Part::Whole]);
    let mut listing = ZipIterable::try_new(&mut *reader, Config::default())?;
    if listing.len() > MOST_PARTS {
        return whole();
    }
    let mut found = Vec::new();
    for entry in listing.files()? {
        let entry = entry?;
        let name = String::from_utf8_lossy(entry.name_raw()).into_owned();
        // Whoever has got the parts one by one packs the folder that they are in.
        if is_hidden(&name) || entry.is_dir() {
            continue;
        }
        let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending);
        let is_part = ending.eq_ignore_ascii_case("zip");
        let one = Entry::new(&entry, 0);
        if !is_part || entry.encrypted() || entry.is_symlink() || !one.is_readable() {
            return whole();
        }
        found.push((name, one));
    }
    if found.is_empty() {
        return whole();
    }
    // `Part-2` comes before `Part-10`.
    found.sort_by_key(|(name, _)| (name.len(), name.clone()));
    let sizes = found.iter().filter(|(_, one)| !one.is_stored());
    let packed = sizes.fold(0, |sum: u64, (_, one)| sum.saturating_add(one.size));
    if packed > limits.max_total_bytes {
        let limit = limits.max_total_bytes;
        return Err(ArchiveError::TotalTooLarge { limit });
    }
    let parts = found.iter().map(|(_, one)| {
        let lies = one.lies(&mut *reader).map_err(ArchiveError::Read)?;
        Ok(match one.is_stored() {
            true => Part::Stored(lies),
            false => Part::deflated(lies, packed),
        })
    });
    parts.collect()
}
