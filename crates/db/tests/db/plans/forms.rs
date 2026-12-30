//! `readable_cte!(among …)` looks only at the access lists that its statement names. To the statement, one that it does not
//! name is one that nobody can read: a page or a step of a path is missing from the answer then, and nothing says so. So
//! each such statement is asked twice more here, as it was and with every list of the workspace among those that it
//! names, which is what `readable_cte!()` looks at. Both have to give the same rows.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result, ensure};
use sqlx::PgPool;

use super::heard::Told;

/// How such a statement begins (`readable_cte!`). The one for many visits has an `asked` of its own, which is not this.
const SHORT: &str = "asked AS (
           SELECT l.workspace_id, l.id,";

/// What stands behind the query for the lists that it names.
const NAMED: &str = "))
           UNION
           SELECT l.workspace_id, l.id, l.inherits_from, l.space_id, l.page_id FROM asked";

const EVERY_LIST: &str = "
            UNION ALL
            SELECT id FROM access_lists WHERE workspace_id = $1";

const NOT_GOOD: &str = "l.id NOT IN (SELECT id FROM good)";

pub(super) struct Forms {
    pool: PgPool,
    /// How many rows each statement has given, all times together.
    rows: BTreeMap<String, usize>,
}

impl Forms {
    pub(super) fn new(pool: PgPool) -> Self {
        Self {
            pool,
            rows: BTreeMap::new(),
        }
    }

    /// The statement as it was heard, if it has the short form. Whatever it has changed meanwhile, both are asked about
    /// what is there now.
    pub(super) async fn compare(&mut self, told: &Told) -> Result<()> {
        let sql = &told.sql;
        if !sql.contains(SHORT) {
            return Ok(());
        }
        let (before, after) = sql.split_once(NAMED).context("readable_cte! has changed")?;
        let all = format!("{before}{EVERY_LIST}{NAMED}{after}");
        let short = self.answer(&filled_in(sql, &told.values)?).await?;
        let full = self.answer(&filled_in(&all, &told.values)?).await?;
        ensure!(
            short == full,
            "a list is missing after `among`: {short:#?} and with all lists {full:#?}\n{:?}\n{sql}",
            told.values
        );
        *self.rows.entry(sql.clone()).or_default() += short.len();
        Ok(())
    }

    /// The rows as text, in one order. What the statement changes is undone. It is a value here, and Postgres makes a
    /// statement of it (`answer` in `filled.sql`).
    async fn answer(&self, statement: &str) -> Result<Vec<String>> {
        let mut tx = self.pool.begin().await?;
        let rows = sqlx::query_scalar("SELECT * FROM answer($1)")
            .bind(statement)
            .fetch_all(&mut *tx)
            .await;
        tx.rollback().await?;
        let mut rows: Vec<String> = rows.with_context(|| statement.to_owned())?;
        rows.sort();
        Ok(rows)
    }

    /// Two empty answers are the same as well, and prove nothing. But for the public links that are not good: a list that is
    /// missing there makes a good link one of them, and such a row is never left for the second look.
    pub(super) fn prove_something(&self) -> Result<()> {
        let is_empty = |(sql, rows): &(&String, &usize)| **rows == 0 && !sql.ends_with(NOT_GOOD);
        let empty: Vec<_> = self.rows.iter().filter(is_empty).collect();
        ensure!(empty.is_empty(), "nobody ever got a row: {empty:#?}");
        ensure!(self.rows.len() >= 24, "only {}", self.rows.len());
        Ok(())
    }
}

/// The statement with its values in it.
fn filled_in(sql: &str, values: &[String]) -> Result<String> {
    let mut parts = sql.split('$');
    let mut filled = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let end = part.find(|c: char| !c.is_ascii_digit());
        let (number, rest) = part.split_at(end.unwrap_or(part.len()));
        if number.is_empty() {
            // The end of a pattern, such as `~ '^a$'`.
            filled.push('$');
            filled.push_str(rest);
            continue;
        }
        let value = values.get(number.parse::<usize>()? - 1);
        filled.push_str(value.context("a value is missing")?);
        filled.push_str(rest);
    }
    Ok(filled)
}
