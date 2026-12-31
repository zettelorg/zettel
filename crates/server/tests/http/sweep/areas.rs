//! Each area as a test of its own, so that they run side by side.

use anyhow::Result;

use super::{
    cases_assistant, cases_bodies, cases_comments, cases_databases, cases_exports, cases_files,
    cases_identity, cases_imports, cases_inbox, cases_live, cases_many, cases_pages,
    cases_previews, cases_properties, cases_public, cases_rows, cases_search, cases_spaces,
    cases_sso, cases_tags, cases_tenancy, cases_tree, cases_versions, sweep,
};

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
async fn sweep_tree() -> Result<()> {
    sweep(cases_tree::cases()).await
}

#[tokio::test]
async fn sweep_previews() -> Result<()> {
    sweep(cases_previews::cases()).await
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
async fn sweep_properties() -> Result<()> {
    sweep(cases_properties::cases()).await
}

#[tokio::test]
async fn sweep_rows() -> Result<()> {
    sweep(cases_rows::cases()).await
}

#[tokio::test]
async fn sweep_databases() -> Result<()> {
    sweep(cases_databases::cases()).await
}

#[tokio::test]
async fn sweep_many() -> Result<()> {
    sweep(cases_many::cases()).await
}

#[tokio::test]
async fn sweep_comments() -> Result<()> {
    sweep(cases_comments::cases()).await
}

#[tokio::test]
async fn sweep_inbox() -> Result<()> {
    sweep(cases_inbox::cases()).await
}

#[tokio::test]
async fn sweep_assistant() -> Result<()> {
    sweep(cases_assistant::cases()).await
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
