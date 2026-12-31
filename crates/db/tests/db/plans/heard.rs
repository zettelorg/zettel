//! What Postgres did for each statement, as it says itself: its module `auto_explain` sends the plan of a statement to
//! whoever asked, beside the answer, and the driver writes that to the log of the program.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context as _, Result};
use serde_json::Value;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};
use zettel_db::{Db, PLANNER};
use zettel_test_support::{TestDb, looked_at};

/// Which plans Postgres uses for a prepared statement. By itself it takes the first kind five times, and then decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Plans {
    /// One for the values of each time.
    ForTheValues,
    /// One for all values, made once.
    ForAllValues,
}

impl Plans {
    const fn setting(self) -> &'static str {
        match self {
            Self::ForTheValues => "force_custom_plan",
            Self::ForAllValues => "force_generic_plan",
        }
    }
}

/// A handle whose connections are set as those of a server, but for the kind of plan, and tell of each statement. Postgres
/// lets only a superuser do that.
pub(super) async fn telling(test_db: &TestDb, plans: Plans) -> Result<Db> {
    let options = PgConnectOptions::clone(&test_db.pool().connect_options())
        .options(PLANNER)
        .options([
            ("plan_cache_mode", plans.setting()),
            ("session_preload_libraries", "auto_explain"),
            ("auto_explain.log_min_duration", "0"),
            ("auto_explain.log_analyze", "on"),
            ("auto_explain.log_timing", "off"),
            ("auto_explain.log_buffers", "on"),
            ("auto_explain.log_format", "json"),
            ("auto_explain.log_level", "notice"),
        ]);
    let pool = PgPoolOptions::new().max_connections(4);
    Ok(Db::from_pool(pool.connect_with(options).await?))
}

/// One statement, and what it took.
#[derive(Debug, Clone)]
pub(super) struct Told {
    pub(super) sql: String,
    /// Each as Postgres would read it in a statement, quoted.
    pub(super) values: Vec<String>,
    /// In its answer.
    pub(super) rows: f64,
    /// That its steps have looked at.
    pub(super) looked_at: f64,
    /// Of 8 kB, read from the memory of Postgres or from the disk.
    pub(super) blocks: f64,
}

impl Told {
    /// Of `duration: 0.123 ms  plan:` and the plan. `None` for whatever else Postgres has to say.
    fn read(message: &str) -> Result<Option<Self>> {
        let Some((_, plan)) = message.split_once("plan:\n") else {
            return Ok(None);
        };
        let told: Value = serde_json::from_str(plan)?;
        // The body of a function such as `folded`, which has no text. For a value that it knows, Postgres runs one while it plans;
        // in a plan for all values it is a part of the statement, which tells of it.
        if told["Query Text"] == "" {
            return Ok(None);
        }
        let plan = told.get("Plan").context("no plan")?;
        let number = |name: &str| plan[name].as_f64().context("a number is missing");
        Ok(Some(Self {
            sql: told["Query Text"].as_str().context("no text")?.to_owned(),
            values: values(told["Query Parameters"].as_str().unwrap_or_default()),
            rows: number("Actual Rows")?,
            looked_at: looked_at(plan),
            blocks: number("Shared Hit Blocks")? + number("Shared Read Blocks")?,
        }))
    }
}

/// Of `$1 = '…', $2 = NULL`, where a quote in a value is there twice.
fn values(list: &str) -> Vec<String> {
    let mut is_quoted = false;
    let one_by_one = list.split(|c| {
        is_quoted ^= c == '\'';
        c == ',' && !is_quoted
    });
    let values = one_by_one.filter_map(|one| one.split_once(" = "));
    values.map(|(_, value)| value.to_owned()).collect()
}

#[derive(Debug, Default)]
struct Lines {
    notices: Vec<String>,
    /// Where statements for a reader were asked, as `src/tree/read.rs:210`.
    places: BTreeSet<String>,
}

/// Listens to this thread, which is the only one of a test.
#[derive(Debug, Clone, Default)]
pub(super) struct Heard(Arc<Mutex<Lines>>);

impl Heard {
    fn with<T>(&self, take: impl FnOnce(&mut Lines) -> T) -> T {
        take(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// The statements since the last time.
    pub(super) fn statements(&self) -> Result<Vec<Told>> {
        let notices = self.with(|lines| std::mem::take(&mut lines.notices));
        let told = notices.iter().map(|notice| Told::read(notice));
        told.filter_map(Result::transpose).collect()
    }

    pub(super) fn places(&self) -> BTreeSet<String> {
        self.with(|lines| lines.places.clone())
    }
}

const NOTICE: &str = "sqlx::postgres::notice";
const ASKED: &str = "zettel_db::asked";

/// The one field of an event of these two kinds.
#[derive(Default)]
struct Line(String);

impl Visit for Line {
    fn record_str(&mut self, _: &Field, value: &str) {
        value.clone_into(&mut self.0);
    }

    fn record_debug(&mut self, _: &Field, value: &dyn std::fmt::Debug) {
        self.0 = format!("{value:?}");
    }
}

impl Subscriber for Heard {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        [NOTICE, ASKED].contains(&metadata.target())
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut line = Line::default();
        event.record(&mut line);
        self.with(|lines| {
            if event.metadata().target() == NOTICE {
                lines.notices.push(line.0);
            } else {
                lines.places.insert(line.0);
            }
        });
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}
