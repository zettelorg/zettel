//! Postgres may use one plan for all values of a statement, and does so by itself when it has run a few times on a
//! connection. A statement that is quick with a plan for its values can then read a hundred times as much, and no
//! test with a small database finds out. So this asks everything that is asked for a reader in a workspace with 9,000
//! pages, once with each kind of plan, and compares the work, which is the same on every machine.
//!
//! A server has only the second kind (`PLANNER`): that spares the planning, and nothing changes after a few times. If a
//! statement fails here, begin with the rows that it is about, and look the rest up one by one: a `LATERAL` with
//! `OFFSET 0` keeps Postgres to that, and `has_level!` asks about a list without a join.
//!
//! **A new statement for a reader is asked in `asked.rs`,** in `parts.rs` if its list comes in parts, or in `several.rs`
//! if it is about several pages. If it names the
//! access lists that it asks about, `forms.rs` finds the one that is missing, as long as somebody asks for a page where that
//! list counts: `Nest` in `filled.rs` has one with other readers on each step of the way.

mod asked;
mod assistant;
mod databases;
mod filled;
mod folders;
mod forms;
mod heard;
mod how_many;
mod parts;
mod several;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use anyhow::{Context as _, Result, ensure};
use zettel_db::{Db, DbError};

use self::filled::Filled;
use self::forms::Forms;
use self::heard::{Heard, Plans, Told, telling};
use crate::doors::sources;

/// How many times as much a statement may read with one plan for all values.
const TIMES: f64 = 4.0;

/// And how much more besides: next to nothing for Postgres, whatever it is a multiple of. It is less than all pages.
const MORE_ROWS: f64 = 5_000.0;
const MORE_BLOCKS: f64 = 300.0;

/// What a statement may look at to give one row, and how much besides, with the plan that a server has. That is all pages
/// five times over: many statements read them once or twice, and one that compares each with something reads far more.
const FOR_EACH: f64 = 30.0;
const BESIDES: f64 = 50_000.0;

/// The work of one statement in one step, however often it was asked there.
#[derive(Debug, Clone, Copy, Default)]
struct Work {
    times: f64,
    rows: f64,
    looked_at: f64,
    blocks: f64,
}

impl Work {
    fn add(&mut self, told: &Told) {
        self.times += 1.0;
        self.rows += told.rows;
        self.looked_at += told.looked_at;
        self.blocks += told.blocks;
    }

    /// Whether this is far more than what the other one took.
    fn is_far_above(self, other: Self) -> bool {
        self.looked_at > TIMES * other.looked_at + MORE_ROWS
            || self.blocks > TIMES * other.blocks + MORE_BLOCKS
    }

    fn is_too_much(self) -> bool {
        self.looked_at > FOR_EACH * self.rows + BESIDES * self.times
    }
}

/// Who asked for what, and with which statement.
type Asked = (String, String, String);

/// Everything asked once, with one kind of plan.
struct Round {
    db: Db,
    heard: Heard,
    work: BTreeMap<Asked, Work>,
    /// Once is enough: what kind of plan Postgres has changes no row.
    forms: Option<Forms>,
}

impl Round {
    fn db(&self) -> &Db {
        &self.db
    }

    /// Waits for `work` and notes its statements. `None` if it is refused.
    async fn ask<T>(
        &mut self,
        (who, what): (&str, &str),
        work: impl Future<Output = Result<T, DbError>>,
    ) -> Result<Option<T>> {
        self.heard.statements()?;
        let answer = Box::pin(work).await;
        for told in self.heard.statements()? {
            let asked = (who.to_owned(), what.to_owned(), told.sql.clone());
            self.work.entry(asked).or_default().add(&told);
            if let Some(forms) = &mut self.forms {
                let compared = forms.compare(&told).await;
                compared.with_context(|| format!("{who}: {what}"))?;
            }
        }
        match answer {
            Ok(answer) => Ok(Some(answer)),
            Err(DbError::Refused(_) | DbError::RefusedNamed { .. }) => Ok(None),
            Err(error) => Err(error).with_context(|| format!("{who}: {what}")),
        }
    }
}

async fn everything(plans: Plans) -> Result<(BTreeMap<Asked, Work>, BTreeSet<String>)> {
    let filled = Filled::new().await?;
    let mut round = Round {
        db: telling(&filled.test_db, plans).await?,
        heard: Heard::default(),
        work: BTreeMap::new(),
        forms: (plans == Plans::ForAllValues).then(|| Forms::new(filled.test_db.pool().clone())),
    };
    let listening = tracing::subscriber::set_default(round.heard.clone());
    let readers = filled.readers(&round.db).await?;
    for (who, _, scope) in &readers {
        asked::reads(&mut round, &filled, (*who, scope)).await?;
        databases::reads(&mut round, &filled, (*who, scope)).await?;
    }
    asked::visits(&mut round, &filled).await?;
    databases::visits(&mut round, &filled).await?;
    parts::of_the_server(&mut round, &filled).await?;
    let callers: Vec<_> = readers
        .iter()
        .map(|(_, caller, _)| caller.clone())
        .collect();
    asked::stands(&mut round, &filled, &callers).await?;
    let [(_, _, owner), _, (_, _, member), _, (_, _, program), _] = &readers[..] else {
        anyhow::bail!("six of them");
    };
    assistant::asks(&mut round, &filled, member).await?;
    for (who, scope) in [("owner", owner), ("member", member), ("program", program)] {
        asked::changes(&mut round, &filled, (who, scope)).await?;
        several::changes(&mut round, &filled, (who, scope)).await?;
        databases::changes(&mut round, &filled, (who, scope)).await?;
    }
    asked::shares(&mut round, &filled, owner).await?;
    asked::imports(&mut round, &filled, owner).await?;
    folders::imports(&mut round, &filled, owner).await?;
    if let Some(forms) = &round.forms {
        forms.prove_something()?;
    }
    drop(listening);
    round.db.close().await;
    filled.end().await?;
    Ok((round.work, round.heard.places()))
}

/// Each line of the sources that asks something for a reader, as `src/tree/read.rs:210`. A function that says who has
/// called it is none of them.
fn places() -> Result<BTreeSet<String>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = BTreeSet::new();
    for (name, _) in sources()? {
        let text = fs::read_to_string(root.join(&name))?;
        let mut passes_on = false;
        let code = text
            .lines()
            .zip(1..)
            .take_while(|(line, _)| *line != "mod tests {");
        for (line, number) in code {
            passes_on = line == "#[track_caller]" || (passes_on && line != "}");
            let asks = ["as_reader", "as_person", "as_assistant_of", "as_visitor"]
                .iter()
                .any(|ask| {
                    let mut calls = line.split(ask).skip(1);
                    calls.any(|rest| rest.starts_with('(') || rest.starts_with("::<"))
                });
            if asks && !passes_on && !line.trim_start().starts_with("//") {
                found.insert(format!("src/{name}:{number}"));
            }
        }
    }
    ensure!(found.len() > 40, "too few places: {}", found.len());
    Ok(found)
}

#[tokio::test]
async fn no_statement_is_far_more_work_with_one_plan_for_all_values() -> Result<()> {
    let (by_value, _) = everything(Plans::ForTheValues).await?;
    let (for_all, asked) = everything(Plans::ForAllValues).await?;

    let asked = asked
        .iter()
        .filter_map(|place| place.split_once("crates/db/"));
    let asked: BTreeSet<_> = asked.map(|(_, place)| place.to_owned()).collect();
    let not_asked: Vec<_> = places()?.difference(&asked).cloned().collect();
    assert!(
        not_asked.is_empty(),
        "no test asks for these. Have each asked for in crates/db/tests/db/plans/asked.rs: {not_asked:#?}"
    );
    parts::are_no_more_work(&for_all)?;

    let mut bad = Vec::new();
    for (step, by_value) in &by_value {
        let (who, what, sql) = step;
        let for_all = for_all.get(step);
        let for_all = for_all.with_context(|| format!("{who}, {what}: not asked twice: {sql}"))?;
        assert!(
            (by_value.rows - for_all.rows).abs() < 0.5,
            "{who}, {what}: other rows, {by_value:?} and {for_all:?}"
        );
        if for_all.is_far_above(*by_value) || for_all.is_too_much() {
            bad.push(format!(
                "{who}, {what}: {by_value:?} for the values, {for_all:?} for all of them\n{sql}"
            ));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n\n"));
    Ok(())
}
