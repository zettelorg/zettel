//! Every area of the API, swept by itself: its cases run together, and the areas beside each other.

use std::collections::BTreeSet;

use anyhow::Result;

use super::promise::promises;
use super::{
    cases_bodies, cases_exports, cases_files, cases_identity, cases_imports, cases_live,
    cases_pages, cases_public, cases_search, cases_spaces, cases_sso, cases_tags, cases_tenancy,
    cases_versions, not_built, sweep,
};

#[test]
fn every_operation_has_a_case() -> Result<()> {
    let mut left: BTreeSet<String> = promises()?.into_keys().collect();
    let areas = [
        cases_identity::cases(),
        cases_tenancy::cases(),
        cases_sso::cases(),
        cases_spaces::cases(),
        cases_pages::cases(),
        cases_live::cases(),
        cases_bodies::cases(),
        cases_versions::cases(),
        cases_files::cases(),
        cases_exports::cases(),
        cases_tags::cases(),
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

#[tokio::test]
async fn sweep_identity() -> Result<()> {
    sweep(cases_identity::cases()).await
}

#[tokio::test]
async fn sweep_tenancy() -> Result<()> {
    sweep(cases_tenancy::cases()).await
}

#[tokio::test]
async fn sweep_sso() -> Result<()> {
    sweep(cases_sso::cases()).await
}

#[tokio::test]
async fn sweep_spaces() -> Result<()> {
    sweep(cases_spaces::cases()).await
}

#[tokio::test]
async fn sweep_pages() -> Result<()> {
    sweep(cases_pages::cases()).await
}

#[tokio::test]
async fn sweep_bodies() -> Result<()> {
    sweep(cases_bodies::cases()).await
}

#[tokio::test]
async fn sweep_versions() -> Result<()> {
    sweep(cases_versions::cases()).await
}

#[tokio::test]
async fn sweep_files() -> Result<()> {
    sweep(cases_files::cases()).await
}

#[tokio::test]
async fn sweep_exports() -> Result<()> {
    sweep(cases_exports::cases()).await
}

#[tokio::test]
async fn sweep_tags() -> Result<()> {
    sweep(cases_tags::cases()).await
}

#[tokio::test]
async fn sweep_imports() -> Result<()> {
    sweep(cases_imports::cases()).await
}

#[tokio::test]
async fn sweep_search() -> Result<()> {
    sweep(cases_search::cases()).await
}

#[tokio::test]
async fn sweep_public() -> Result<()> {
    sweep(cases_public::cases()).await
}

#[tokio::test]
async fn sweep_live() -> Result<()> {
    sweep(cases_live::cases()).await
}
