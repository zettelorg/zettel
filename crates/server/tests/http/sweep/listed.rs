//! Which cases there are: one for every operation of the document, and which of them have no handler yet.

use std::collections::BTreeSet;

use anyhow::Result;

use super::promise::promises;
use super::{
    cases_assistant, cases_bodies, cases_comments, cases_databases, cases_exports, cases_files,
    cases_identity, cases_imports, cases_live, cases_many, cases_pages, cases_previews,
    cases_properties, cases_public, cases_rows, cases_search, cases_spaces, cases_sso, cases_tags,
    cases_tenancy, cases_versions,
};

/// The routes whose handler is a stub. The sweep fails on one that answers, so the lists can only get
/// shorter.
fn not_built() -> impl Iterator<Item = &'static str> {
    let areas = [
        cases_files::NOT_BUILT,
        cases_imports::NOT_BUILT,
        cases_properties::NOT_BUILT,
        cases_rows::NOT_BUILT,
        cases_databases::NOT_BUILT,
        cases_many::NOT_BUILT,
    ];
    areas.into_iter().flatten().copied()
}

pub(super) fn is_built(op: &str) -> bool {
    not_built().all(|stub| stub != op)
}

#[test]
fn every_operation_has_a_case() -> Result<()> {
    let mut left: BTreeSet<String> = promises()?.into_keys().collect();
    let areas = [
        cases_identity::cases(),
        cases_tenancy::cases(),
        cases_sso::cases(),
        cases_spaces::cases(),
        cases_pages::cases(),
        cases_previews::cases(),
        cases_live::cases(),
        cases_bodies::cases(),
        cases_versions::cases(),
        cases_files::cases(),
        cases_exports::cases(),
        cases_tags::cases(),
        cases_properties::cases(),
        cases_rows::cases(),
        cases_databases::cases(),
        cases_many::cases(),
        cases_comments::cases(),
        cases_assistant::cases(),
        cases_imports::cases(),
        cases_search::cases(),
        cases_public::cases(),
    ];
    for case in areas.iter().flatten() {
        assert!(
            left.remove(case.op),
            "{} is not in the OpenAPI document, or has two cases",
            case.op
        );
    }
    assert!(left.is_empty(), "no case for {left:?}");
    let cases = || areas.iter().flatten();
    let unknown: Vec<_> = not_built()
        .filter(|op| cases().all(|case| case.op != *op))
        .collect();
    assert!(unknown.is_empty(), "NOT_BUILT without a case: {unknown:?}");
    Ok(())
}
