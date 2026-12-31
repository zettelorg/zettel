//! Who comes to the small server by other ways than the fixtures: through a sign-in provider, and as a program.

use anyhow::{Result, bail, ensure};
use serde_json::json;
use zettel_api::{
    AppSignIn, CreatedScimSecret, MarkdownBody, PageId, ScimSettings, SsoRedirect, SsoRulePreview,
    StartSso, TokenScope,
};
use zettel_e2e::{Person, Provider, Settings, Stage, shipped};

use crate::things::append;

/// Cleo as the provider knows her: in two of its groups, and with the address `shipped::NEWCOMER`.
const CLEO: &str = "cleo:cooks,bakers:cleo@example.org";

/// Dora, who only ever comes by the list of the provider: `shipped::LISTED`.
const DORA: &str = "dora:cooks,bakers:dora@example.org";

/// Finn, whose account the list made as well. He had another one all along: see `rest.rs`.
pub(crate) const FINN: &str = "finn@example.org";

/// Everybody whom the provider knows.
pub(crate) const AT_THE_PROVIDER: [&str; 3] = [CLEO, DORA, "finn:cooks:finn@example.org"];

/// The rules of the server about the groups of the provider: one makes a member of the first workspace, and one
/// fills a group there. The provider gives a token to ask it with again.
pub(crate) fn by_rules(settings: Settings) -> Settings {
    settings
        .set("ZETTEL_OIDC_SCOPES", "openid profile email offline_access")
        .set("ZETTEL_OIDC_NEW_ACCOUNTS", "anyone")
        .set("ZETTEL_OIDC_WORKSPACES", "cooks=a:member:follow")
        .set("ZETTEL_OIDC_GROUPS", "bakers=a:Friends")
}

/// Cleo signs in at the provider, and has an account and a place in the first workspace from then on. An admin adds
/// a rule, and the provider sends its list, by which the others come. Somebody disconnects their account, and Cleo is on
/// her way into the desktop app.
pub(crate) async fn come(stage: &Stage, provider: &mut Provider) -> Result<()> {
    ensure!(
        CLEO.ends_with(shipped::NEWCOMER) && DORA.ends_with(shipped::LISTED),
        "others"
    );
    let server = stage.server.url();
    let (_, landed) = provider.sign_in(server, "cleo", "/w/a").await?;
    ensure!(landed == "/w/a", "she is at {landed}");
    let root = Person::signed_in(stage.server.url(), &stage.world.instance_admin)?;
    // Before the list comes: a preview counts for the people of that moment alone.
    add_a_rule(&root).await?;
    send_the_list(&root, provider).await?;
    disconnect(stage).await?;
    begin_in_the_app(stage, provider).await
}

/// The provider gets a secret, and sends everybody and their groups with it.
async fn send_the_list(root: &Person, provider: &mut Provider) -> Result<()> {
    let make = root.call("create_scim_secret", &[]);
    let make = make.body(&json!({ "before": "ends_now" }));
    let CreatedScimSecret { secret } = make.get().await?;
    let settings: ScimSettings = root.call("get_scim_settings", &[]).get().await?;
    let list = format!("list {} {}", settings.address, secret.expose());
    provider.have_done(&list).await
}

/// The admin of the server looks at what a rule would do, and says yes. Nobody is in its group.
async fn add_a_rule(root: &Person) -> Result<()> {
    let rule = json!({
        "gives": "workspace", "group": shipped::RULED_GROUP, "workspace": "a", "role": "guest",
        "effect": "follow", "make": null,
    });
    let edit = json!({ "edit": "add", "rule": rule });
    let shown = root.call("preview_sso_rules", &[]).body(&edit);
    let shown: SsoRulePreview = shown.get().await?;
    let yes = json!({ "edit": edit, "seen": shown.seen });
    root.call("change_sso_rules", &[])
        .body(&yes)
        .done()
        .await
        .map_err(Into::into)
}

/// The admin of the workspace has a password and was connected to the provider. They end that.
async fn disconnect(stage: &Stage) -> Result<()> {
    let admin = &stage.world.a.admin;
    let issuers = stage
        .db
        .texts("SELECT DISTINCT issuer FROM identities", &[]);
    let [Some(issuer)] = &issuers.await?[..] else {
        bail!("not one provider");
    };
    admin.connect(stage.db.pool(), issuer, None).await?;
    let admin = Person::signed_in(stage.server.url(), admin)?;
    let disconnect = admin.call("disconnect_provider", &[&"oidc"]);
    Ok(disconnect.done().await?)
}

/// Cleo has signed in at the provider for the desktop app, and looks at the question whether it was she.
async fn begin_in_the_app(stage: &Stage, provider: &Provider) -> Result<()> {
    let app: AppSignIn = serde_json::from_value(json!({
        "purpose": "sign_in", "challenge": "27".repeat(32), "state": "cd".repeat(32), "port": 49_152,
    }))?;
    let browser = Person::stranger(stage.server.url())?;
    let start = browser.call("start_sso_sign_in", &[&"oidc"]);
    let SsoRedirect { url } = start.body(&StartSso::App { app }).get().await?;
    let landed = provider.log_in(&browser, &url, "cleo").await?;
    ensure!(
        landed.ends_with("/app-sign-in/question"),
        "she is at {landed}"
    );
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
