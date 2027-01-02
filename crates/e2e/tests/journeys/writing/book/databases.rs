//! Databases of a writer, with one column each: a number that is called `Effort`.

use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::Rng;

use super::{Book, Key, Made};

#[derive(Debug, Clone, Copy)]
pub(in crate::writing) enum DatabaseChange {
    /// A database with its column and a view: all of it, or nothing.
    Make { below: Option<Key> },
    /// A row with a number in that column.
    AddRow { database: Key },
    /// Another number for a row.
    Set(Key),
    /// Its rows, at the end of the text of a page.
    Show { database: Key, page: Key },
}

/// What [`Book::SHOW_ROWS`] is among the kinds that are about databases.
const SHOW: u32 = Book::SHOW_ROWS - Book::OF_DATABASES;

impl Book {
    pub(super) fn think_of_databases(
        &self,
        kind: u32,
        dice: &mut impl Rng,
    ) -> Option<DatabaseChange> {
        let known = self.pages.iter();
        let live = known.filter(|(_, page)| page.id.is_some() && page.trashed_with.is_none());
        let is_database = |key: Key| self.pages[&key].is_database;
        let pages: Vec<Key> = live.clone().map(|(key, _)| *key).collect();
        let fitting: Vec<Key> = live
            .filter(|(key, page)| match kind {
                0 => true,
                1 | SHOW => is_database(**key),
                _ => page.above.is_some_and(is_database),
            })
            .map(|(key, _)| *key)
            .collect();
        let mut one_of = |keys: &[Key]| {
            let at = usize::try_from(dice.next_u32()).unwrap();
            at.checked_rem(keys.len()).map(|at| keys[at])
        };
        let one = one_of(&fitting);
        Some(match kind {
            0 => DatabaseChange::Make { below: one },
            1 => DatabaseChange::AddRow { database: one? },
            SHOW => DatabaseChange::Show {
                database: one?,
                page: one_of(&pages)?,
            },
            _ => DatabaseChange::Set(one?),
        })
    }

    /// The number that the next change of a row gives it: another one each time.
    pub(in crate::writing) fn next_effort(&self) -> u32 {
        self.next
    }

    /// What is above a page, if that is a page.
    fn database_of(&self, row: Key) -> Key {
        self.pages[&row].above.unwrap()
    }

    pub(super) fn change_databases(
        &mut self,
        change: DatabaseChange,
        title: String,
        made: Option<Made>,
    ) {
        // The number that was next before this change.
        let key = self.next - 1;
        match change {
            DatabaseChange::Make { below } => {
                self.make((below, title), None, made);
                self.page(key).is_database = true;
            }
            DatabaseChange::AddRow { database } => {
                self.make((Some(database), title), None, made);
                self.page(key).efforts.insert(database, key);
            }
            DatabaseChange::Set(row) => {
                let database = self.database_of(row);
                self.page(row).efforts.insert(database, key);
            }
            DatabaseChange::Show { database, page } => {
                self.page(page).shows.insert(database);
            }
        }
    }

    /// A database that is gone for good takes its column along, and with it every value, wherever that is.
    pub(super) fn lose_columns_of(&mut self, gone: &BTreeSet<Key>) {
        for page in self.pages.values_mut() {
            page.efforts.retain(|database, _| !gone.contains(database));
        }
    }

    /// The copy of a database has a column of its own, and what was copied with it has its values in that one.
    pub(super) fn give_columns_to(&mut self, copies: &BTreeMap<Key, Key>) {
        for copy in copies.values() {
            let efforts = std::mem::take(&mut self.page(*copy).efforts).into_iter();
            let now = |database| copies.get(&database).copied().unwrap_or(database);
            self.page(*copy).efforts = efforts.map(|(of, effort)| (now(of), effort)).collect();
            // And where its rows are shown by what was copied with it, those of the copy are.
            let shows = std::mem::take(&mut self.page(*copy).shows).into_iter();
            self.page(*copy).shows = shows.map(now).collect();
        }
    }

    pub(super) fn picture_of_databases(&self) -> impl Iterator<Item = String> {
        self.pages.values().flat_map(|page| {
            let one = page.is_database.then(|| {
                let title = &page.title;
                format!("database {title}, 1 columns, 1 views")
            });
            let efforts = page.efforts.iter().map(|(database, effort)| {
                let database = &self.pages[database].title;
                format!("effort {effort} on {} of {database}", page.title)
            });
            // One that is gone for good leaves its place in the text behind, and nothing that it could show.
            let shown = page.shows.iter().filter_map(|database| {
                let database = &self.pages.get(database)?.title;
                Some(format!("rows of {database} on {}", page.title))
            });
            one.into_iter().chain(efforts).chain(shown)
        })
    }
}
