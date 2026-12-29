//! Pages for people without an account, as they and the people who share them see it.

mod address;
mod consent;
mod dialog;
mod files;
mod limits;
mod marked;
mod packed;
mod shown;
mod told;
mod wrong;

use anyhow::{Context as _, Result};
use axum::http::Method;
use serde_json::Value;
use zettel_api::{CreatedPublicLink, PageId, PublicLinkId};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, Fixture, PageWorld, PublicWorld, World};

use crate::support::{Answer, App};
use crate::tenancy::{send, uri};

/// A workspace with a page that everybody can read.
pub(super) struct Stage {
    pub(super) db: TestDb,
    pub(super) app: App,
    pub(super) world: World,
    pub(super) pages: PageWorld,
    pub(super) public: PublicWorld,
}

impl Stage {
    pub(super) async fn new() -> Result<Self> {
        let db = TestDb::new().await?;
        let world = World::create(&db).await?;
        let pages = PageWorld::create(&db, &world.a).await?;
        Ok(Self {
            public: PublicWorld::create(&db, &world.a, &pages).await?,
            pages,
            app: App::new(&db),
            world,
            db,
        })
    }

    /// Asks as somebody without an account who has the link of the open page.
    pub(super) async fn visit(&self, rest: &str) -> Result<Answer> {
        visit(&self.app, &self.public.secret, rest).await
    }
}

/// Asks with a link, and nothing else.
pub(super) async fn visit(app: &App, secret: &str, rest: &str) -> Result<Answer> {
    let uri = format!("/api/shared/{secret}{rest}");
    app.call(Method::GET, &uri).send().await
}

pub(super) fn page(page: PageId) -> String {
    format!("/pages/{}", page.0)
}

/// The links of a page, or one of them with what comes after its id.
pub(crate) fn links(
    workspace: &Fixture,
    page: PageId,
    link: Option<(PublicLinkId, &str)>,
) -> String {
    let rest = link.map(|(link, rest)| format!("/{}{rest}", link.0));
    let rest = rest.unwrap_or_default();
    uri(workspace, &format!("/pages/{}/public-links{rest}", page.0))
}

/// The secret in an address, which has to be one of this server.
pub(crate) fn secret_in(address: &str) -> Result<&str> {
    let secret = address.strip_prefix("http://localhost:8080/shared/");
    let secret = secret.with_context(|| address.to_owned())?;
    anyhow::ensure!(secret.len() == 64, "it has not 256 bits: {secret}");
    Ok(secret)
}

/// Gives a link that a fixture has made a new address, as its keeper asks for one. The fixtures cannot seal
/// an address, so nothing is kept of theirs: of this one the server keeps what it needs to show it again.
/// Returns the secret in it.
pub(crate) async fn keep_address(
    app: &App,
    workspace: &Fixture,
    keeper: &Actor,
    (page, link): (PageId, PublicLinkId),
) -> Result<String> {
    let renew = links(workspace, page, Some((link, "/address")));
    let renewed = send(app, keeper, Method::POST, &renew, Value::Null).await?;
    let renewed: CreatedPublicLink = renewed.json()?;
    Ok(secret_in(renewed.address.expose())?.to_owned())
}
