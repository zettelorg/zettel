//! What Postgres has done for a statement, as `EXPLAIN (ANALYZE, FORMAT JSON)` says it.

use serde_json::Value;

/// How many rows all steps of a plan have looked at, those that they left out as well.
#[must_use]
pub fn looked_at(plan: &Value) -> f64 {
    let number = |name: &str| plan[name].as_f64().unwrap_or_default();
    let here = number("Actual Rows")
        + number("Rows Removed by Filter")
        + number("Rows Removed by Index Recheck")
        + number("Rows Removed by Join Filter");
    let steps = plan["Plans"].as_array().into_iter().flatten();
    here * number("Actual Loops") + steps.map(looked_at).sum::<f64>()
}
