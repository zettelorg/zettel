//! Whether every database has a view, and every view can be read.

use zettel_db::DbError;

use super::{Look, News, PART, readable};

const DATABASES: &str = "databases";

impl<F: FnMut(News)> Look<'_, F> {
    pub(super) async fn at_databases(&mut self) -> Result<(), DbError> {
        let mut walk = self.through(DATABASES);
        loop {
            match readable(self.db.inspect_databases(&mut walk, PART).await)? {
                Some(Some(part)) => {
                    self.found.databases += part.looked_at;
                    for damaged in part.damaged {
                        self.found.damaged_databases += 1;
                        (self.tell)(News::DamagedDatabase(damaged));
                    }
                }
                // What cannot be read here is known since the tables were read.
                Some(None) | None => return Ok(()),
            }
        }
    }
}
