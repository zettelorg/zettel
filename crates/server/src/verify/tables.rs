//! Whether everything that is stored can be read from the disk.

use zettel_db::DbError;

use super::{Disk, Look, News, readable};

impl<F: FnMut(News)> Look<'_, F> {
    pub(super) async fn at_tables(&mut self) -> Result<(), DbError> {
        let tables = self.db.tables().await?;
        for table in &tables {
            if readable(self.db.read_table(table).await)?.is_none() {
                self.damaged.insert(table.name.clone());
                self.found.disk = Disk::Failing;
                self.found.damaged_tables += 1;
                let name = table.name.clone();
                (self.tell)(News::DamagedTable { name });
            }
            self.found.tables += 1;
            (self.tell)(News::Tables {
                done: self.found.tables,
                of: tables.len() as u64,
            });
        }
        Ok(())
    }
}
