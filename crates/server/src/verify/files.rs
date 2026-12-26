//! Whether every file is what was sent.

use std::collections::HashSet;

use uuid::Uuid;
use zettel_db::DbError;
use zettel_db::files::{BlobDamage, BlobState, FilePlace, KeptBlob};

use super::{Disk, Look, News, PART, readable};

const BLOBS: &str = "blobs";

impl<F: FnMut(News)> Look<'_, F> {
    pub(super) async fn at_files(&mut self) -> Result<(), DbError> {
        let is_damaged = self.damaged.contains(BLOBS);
        let mut walk = self.through(BLOBS);
        let mut seen = HashSet::new();
        loop {
            let part = match readable(self.db.next_blobs(&mut walk, PART).await)? {
                Some(None) => break,
                Some(Some(part)) => part,
                None => continue,
            };
            if is_damaged {
                seen.extend(part.iter().map(|kept| kept.blob.id()));
            }
            for kept in &part {
                self.at_file(kept).await?;
                (self.tell)(News::Files {
                    done: self.found.files,
                    of: self.totals.files.max(self.found.files),
                });
            }
        }
        if is_damaged {
            self.at_lost_files(&seen).await?;
        }
        Ok(())
    }

    async fn at_file(&mut self, kept: &KeptBlob) -> Result<(), DbError> {
        match self.db.inspect_blob(kept).await? {
            BlobState::Gone => return Ok(()),
            BlobState::Whole => {}
            BlobState::Damaged(damage) => {
                if damage == BlobDamage::Unreadable {
                    self.found.disk = Disk::Failing;
                }
                let places = readable(self.db.places_of(&kept.blob).await)?;
                self.name_file(places.unwrap_or_default(), damage);
            }
        }
        self.found.files += 1;
        self.found.file_bytes += kept.size;
        Ok(())
    }

    fn name_file(&mut self, places: Vec<FilePlace>, damage: BlobDamage) {
        self.found.damaged_files += 1;
        (self.tell)(News::DamagedFile { places, damage });
    }

    /// Names the files of which nobody can read any more where their bytes are.
    async fn at_lost_files(&mut self, seen: &HashSet<Uuid>) -> Result<(), DbError> {
        let mut walk = self.walk.by_block();
        loop {
            let part = match readable(self.db.next_files(&mut walk).await)? {
                Some(None) => return Ok(()),
                Some(Some(part)) => part,
                None => continue,
            };
            for file in part.iter().filter(|file| !seen.contains(&file.blob)) {
                // One that somebody has sent since can be read.
                if readable(self.db.find_blob(file).await)?.is_none() {
                    self.found.files += 1;
                    self.name_file(vec![file.place], BlobDamage::Unreadable);
                }
            }
        }
    }
}
