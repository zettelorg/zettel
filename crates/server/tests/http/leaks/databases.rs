//! Databases: which pages are one, what they are made of, and what the tree leaves out because of them.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result, ensure};
use serde::Deserialize;
use uuid::Uuid;
use zettel_test_support::TestDb;

use super::known::{Known, ids_in, marks};
use super::people::Caller;
use super::truth::Truth;

const STATE: &str = "SELECT json_build_object(
  'pages', (SELECT coalesce(json_agg(page_id ORDER BY page_id), '[]') FROM databases),
  'views', (SELECT coalesce(json_agg(json_build_array(database_id, id) ORDER BY id), '[]') FROM database_views),
  'about_views', (SELECT coalesce(json_agg(json_build_array(database_id, id, name || ' ' || version) ORDER BY id), '[]') FROM database_views),
  'rows', (SELECT coalesce(json_agg(row ORDER BY row), '[]') FROM (
      SELECT 'databases ' || to_jsonb(d)::text FROM databases d
      UNION ALL SELECT 'database_columns ' || to_jsonb(c)::text FROM database_columns c
      UNION ALL SELECT 'database_views ' || to_jsonb(v)::text FROM database_views v) AS all_of (row)))::text";

/// What is stored of databases, at one moment.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub(super) struct Stored {
    /// The pages that are one.
    pages: Vec<Uuid>,
    /// Each view after the page of its database.
    pub(super) views: Vec<(Uuid, Uuid)>,
    /// The same with the name and the version of each.
    about_views: Vec<(Uuid, Uuid, String)>,
    /// Every row of their tables as it is, so that a change of any of them is one of the truth.
    rows: Vec<String>,
}

impl Stored {
    pub(super) async fn read(db: &TestDb) -> Result<Self> {
        let rows = db.texts(STATE, &[]).await?;
        let row = rows.into_iter().flatten().next().context("no rows")?;
        Ok(serde_json::from_str(&row)?)
    }

    /// Only those of some pages.
    pub(super) fn keep(&mut self, is_one: impl Fn(Uuid) -> bool) {
        self.pages.retain(|page| is_one(*page));
        self.views.retain(|(page, _)| is_one(*page));
    }

    /// Whether the tree leaves a page out for this caller: it is a row of a database that they can open, which
    /// lists its rows itself. A row of a database that they cannot open is in the tree, as any page is that
    /// was shared with them alone.
    pub(super) fn lists(&self, truth: &Truth, caller: &Caller, page: Uuid) -> bool {
        let above = truth.page(page).and_then(|page| page.parent);
        let database = above.filter(|above| self.pages.contains(above));
        let database = database.and_then(|database| truth.page(database));
        database.is_some_and(|database| truth.on_page(caller, database) > 0)
    }

    /// Fails unless somebody reads a row of a database that they cannot open. Only such a reader shows that the
    /// tree leaves out no more than the rows that a database lists for them.
    pub(super) fn has_a_row_alone(&self, truth: &Truth, callers: &[Caller]) -> Result<()> {
        let is_row = |page: &&super::truth::Page| {
            let above = page.parent.filter(|above| self.pages.contains(above));
            above.is_some() && page.trash_root.is_none()
        };
        let reads_alone = |row: &super::truth::Page| {
            let alone = |caller: &Caller| {
                truth.on_page(caller, row) > 0 && !self.lists(truth, caller, row.id)
            };
            callers.iter().any(alone)
        };
        let found = truth.pages.iter().filter(is_row).any(reads_alone);
        ensure!(found, "nobody reads a row without its database");
        Ok(())
    }

    /// Whether a question that names a view is asked about this page. A database is asked for every view there is,
    /// in either workspace: that is where a view of another database could show. Any other page is asked for the
    /// first of them and for one that is not there: before anything looks at the view, the page has let the caller
    /// in or has not.
    pub(super) fn asks(&self, page: Option<Uuid>, question: &str) -> bool {
        let is_one = page.is_some_and(|page| self.pages.contains(&page));
        let mut others = self.views.iter().skip(1);
        is_one || !others.any(|(_, view)| question.contains(&view.to_string()))
    }

    /// What an answer may name of the views of the databases in a workspace: those of every database that the caller can open.
    /// Its columns are in `properties.rs`.
    pub(super) fn known_in(&self, truth: &Truth, workspace: Uuid, caller: &Caller) -> Known {
        let mut known = Known::default();
        for (database, view, about) in &self.about_views {
            let page = truth.page(*database);
            let page = page.filter(|page| page.workspace == workspace);
            if page.is_some_and(|page| truth.on_page(caller, page) > 0) {
                known.ids.insert(*view);
                known.ids.extend(ids_in(about));
                known.marks.extend(marks(about));
            }
        }
        known
    }

    /// Those of `pages` that are one.
    pub(super) fn among(&self, pages: &BTreeSet<Uuid>) -> BTreeSet<Uuid> {
        let here = self.pages.iter().filter(|page| pages.contains(page));
        here.copied().collect()
    }

    /// What somebody with a public link may know of the views of these databases: what each is called, and nothing of what it asks.
    pub(super) fn for_visitors(&self, databases: &BTreeSet<Uuid>) -> Known {
        let mut known = Known::default();
        for (_, view, about) in self
            .about_views
            .iter()
            .filter(|it| databases.contains(&it.0))
        {
            known.ids.insert(*view);
            known.marks.extend(marks(about));
        }
        known
    }

    /// The databases of a workspace that are not in the trash.
    pub(super) fn live(&self, truth: &Truth, workspace: Uuid) -> Vec<Uuid> {
        let pages = self.pages.iter().filter_map(|id| truth.page(*id));
        let live = pages.filter(|page| page.workspace == workspace && page.trash_root.is_none());
        live.map(|page| page.id).collect()
    }

    /// The databases of a workspace that a caller can open and that are not in the trash.
    pub(super) fn open_to<'a>(
        &'a self,
        truth: &'a Truth,
        workspace: Uuid,
        caller: &'a Caller,
    ) -> impl Iterator<Item = Uuid> + 'a {
        let pages = self.pages.iter().filter_map(|id| truth.page(*id));
        let open = pages.filter(move |page| {
            page.workspace == workspace
                && page.trash_root.is_none()
                && truth.on_page(caller, page) > 0
        });
        open.map(|page| page.id)
    }
}
