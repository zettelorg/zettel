//! Properties, their options, and what pages have of them.
//!
//! A tag is an option of the one property of a workspace that has the role `tags`: what is known of those is
//! in `truth.rs`, as before. Everything else is here.

use anyhow::{Context as _, Result, ensure};
use serde::Deserialize;
use uuid::Uuid;
use zettel_test_support::TestDb;

use super::known::Known;
use super::people::Caller;
use super::truth::Truth;

const STATE: &str = "SELECT json_build_object(
  'rows', (SELECT coalesce(json_agg(row ORDER BY row), '[]') FROM (
      SELECT 'properties ' || to_jsonb(p)::text FROM properties p
      UNION ALL SELECT 'property_options ' || to_jsonb(o)::text FROM property_options o
      UNION ALL SELECT 'property_values ' || to_jsonb(v)::text FROM property_values v) AS all_of (row)))::text";

/// What is stored of properties, at one moment.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub(super) struct Stored {
    /// Every row of their tables as it is, so that a change of any of them is one of the truth.
    rows: Vec<String>,
}

impl Stored {
    pub(super) async fn read(db: &TestDb) -> Result<Self> {
        let rows = db.texts(STATE, &[]).await?;
        let row = rows.into_iter().flatten().next().context("no rows")?;
        Ok(serde_json::from_str(&row)?)
    }

    /// Fails if there is not one of each kind with a name that is a mark: then nothing here could be told to
    /// anybody, and the test would say nothing.
    pub(super) fn is_marked(&self) -> Result<()> {
        for mark in ["PROP-", "OPTION-", "CELL-", "TAG-"] {
            let has = self.rows.iter().any(|row| row.contains(mark));
            ensure!(has, "nothing is called {mark}");
        }
        Ok(())
    }

    /// What an answer may name of the properties in a workspace, their options, and the values that pages
    /// have. No route shows one so far, so nobody may be told of any.
    pub(super) fn known_in(&self, _truth: &Truth, _workspace: Uuid, _caller: &Caller) -> Known {
        Known::default()
    }
}
