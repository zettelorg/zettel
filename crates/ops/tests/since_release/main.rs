//! The document of today beside that of the last release, which is `crates/e2e/shipped/openapi.json`: whatever would fail or
//! find something missing that worked with that release has to be in `accepted.rs`, with a reason.
//!
//! A release may break programs that people have written, and nobody may do it without knowing.

mod accepted;
mod breaks;

use std::collections::BTreeSet;

use serde_json::Value;

use self::accepted::ACCEPTED;
use self::breaks::between;

const RELEASED: &str = include_str!("../../../e2e/shipped/openapi.json");
const TODAY: &str = include_str!("../../../../api/openapi.json");

/// Whether `accepted` is this break, or the type or the route that it is in.
fn covers(accepted: &str, found: &str) -> bool {
    let rest = found.strip_prefix(accepted);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', ':', '(', '[', '?', ' ']))
}

#[test]
fn nothing_ends_without_a_reason() -> serde_json::Result<()> {
    let released: Value = serde_json::from_str(RELEASED)?;
    let found = between(&released, &serde_json::from_str(TODAY)?);
    let accepted = || ACCEPTED.iter().flat_map(|(what, _)| what.iter().copied());
    let unknown: Vec<_> = found
        .iter()
        .filter(|found| !accepted().any(|it| covers(it, found)))
        .collect();
    assert!(
        unknown.is_empty(),
        "programs that work with the last release would not work any more. Keep what they use, marked as deprecated, or \
         say in {} why it has to go: {unknown:#?}",
        "crates/ops/tests/since_release/accepted.rs",
    );
    let stale: Vec<_> = accepted()
        .filter(|it| !found.iter().any(|found| covers(it, found)))
        .collect();
    assert!(
        stale.is_empty(),
        "these are as they were in the last release, so take them off the list: {stale:#?}"
    );
    let all: Vec<_> = accepted().collect();
    let once: BTreeSet<_> = all.iter().collect();
    assert_eq!(all.len(), once.len(), "something is on the list twice");
    assert!(ACCEPTED.iter().all(|(_, why)| why.len() > 20));
    Ok(())
}

/// Or nothing would ever be found.
#[test]
fn a_document_is_like_itself_and_an_empty_one_has_nothing() -> serde_json::Result<()> {
    let released: Value = serde_json::from_str(RELEASED)?;
    assert_eq!(between(&released, &released), BTreeSet::new());
    assert!(between(&released, &Value::Null).len() > 100);
    Ok(())
}
