//! Whether what search knows of the meaning of pages can be read.

use zettel_db::DbError;

use super::{Look, News, PART, readable};

const MEANINGS: &str = "page_meaning";

impl<F: FnMut(News)> Look<'_, F> {
    pub(super) async fn at_meanings(&mut self) -> Result<(), DbError> {
        // What is in blocks that cannot be read is made anew, and that there are some is known since the tables were read.
        if self.damaged.contains(MEANINGS) {
            return Ok(());
        }
        let mut walk = self.walk;
        while let Some(Some(part)) = readable(self.db.inspect_meanings(&mut walk, PART).await)? {
            self.found.meanings += part.looked_at;
            for page in part.damaged {
                self.found.damaged_meanings += 1;
                (self.tell)(News::DamagedMeaning { page });
            }
        }
        Ok(())
    }
}
