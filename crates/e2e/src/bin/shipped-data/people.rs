//! Who comes to the small server by other ways than the fixtures: through a sign-in provider, and as a program.

use anyhow::{Result, ensure};
use zettel_api::{MarkdownBody, PageId, TokenScope};
use zettel_e2e::{Person, Provider, Settings, Stage, shipped};

use crate::things::append;

/// Cleo as the provider knows her: in two of its groups, and with the address `shipped::NEWCOMER`.
pub(crate) const AT_THE_PROVIDER: &str = "cleo:cooks,bakers:cleo@example.org";

/// The rules of the server about the groups of the provider: one makes a member of the first workspace, and one
/// fills a group there.
pub(crate) fn by_rules(settings: Settings) -> Settings {
    settings
        .set("ZETTEL_OIDC_NEW_ACCOUNTS", "anyone")
        .set("ZETTEL_OIDC_WORKSPACES", "cooks=a:member:follow")
        .set("ZETTEL_OIDC_GROUPS", "bakers=a:Friends")
}

/// Cleo signs in at the provider, and has an account and a place in the first workspace from then on.
pub(crate) async fn come(stage: &Stage, provider: &Provider) -> Result<()> {
    ensure!(AT_THE_PROVIDER.ends_with(shipped::NEWCOMER), "another one");
    let server = stage.server.url();
    let (_, landed) = provider.sign_in(server, "cleo", "/w/a").await?;
    ensure!(landed == "/w/a", "she is at {landed}");
    Ok(())
}

/// A program of the member's reads the plan and adds a line to the list, with a token.
pub(crate) async fn run_a_program(stage: &Stage, list: PageId) -> Result<()> {
    let a = &stage.world.a;
    let secret = a.api_token(&stage.db, &a.member, TokenScope::Write).await?;
    let program = Person::program(stage.server.url(), &secret)?.member_of(a.id);
    let read = program.call("read_page", &[&stage.pages.root]);
    read.get::<MarkdownBody>().await?;
    append(&program, list, shipped::LIST.1).await
}
