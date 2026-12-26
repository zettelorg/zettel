//! What the pages and people in a text are called, for the one who reads or writes it.

use zettel_api::Block;
use zettel_db::{Db, Scope};
use zettel_doc::blocks::{Links, links};
use zettel_doc::markdown::Names;

use crate::app_error::AppError;

/// Names that are looked up when a text has them. A name that the caller may not know is asked for once and
/// then missing, like that of something that is not there.
#[derive(Debug)]
pub(super) struct NameBook<'a> {
    db: &'a Db,
    scope: &'a Scope,
    asked: Links,
    names: Names,
}

impl<'a> NameBook<'a> {
    pub(super) fn new(db: &'a Db, scope: &'a Scope) -> Self {
        Self {
            db,
            scope,
            asked: Links::default(),
            names: Names::default(),
        }
    }

    pub(super) fn names(&self) -> &Names {
        &self.names
    }

    /// Looks up what is named in `blocks`. `false`: all of it was looked up before.
    pub(super) async fn learn(&mut self, blocks: &[Block]) -> Result<bool, AppError> {
        let Links { pages, people, .. } = links(blocks);
        let pages = pages.difference(&self.asked.pages).copied().collect();
        let people = people.difference(&self.asked.people).copied().collect();
        let new = self.db.names(self.scope, &pages, &people).await?;
        let is_new = !(pages.is_empty() && people.is_empty());
        self.asked.pages.extend(pages);
        self.asked.people.extend(people);
        self.names.pages.extend(new.pages);
        self.names.people.extend(new.people);
        Ok(is_new)
    }
}
