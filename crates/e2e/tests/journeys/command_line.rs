//! The same lives as in the other files, with nothing but `ztl`.

use anyhow::{Context as _, Result};
use serde::de::DeserializeOwned;
use zettel_api::{
    AccountStatus, AdminUser, ApiToken, AuditAction, AuditPage, CreatedApiToken, CreatedInvite,
    Group, Member, Page, PageSharing, SessionInfo, SharingMode, Space, SpaceId, TokenScope,
    TreePage, WorkspaceSummary,
};
use zettel_e2e::{Server, Settings, Stage, shell};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::PASSWORD;
use zettel_test_support::shell::{Ran, Shell};

/// What a command answers, as a program reads it.
pub(crate) async fn json<T: DeserializeOwned>(shell: &Shell, line: &str) -> Result<T> {
    let ran = shell.run(&format!("{line} -o json")).await?;
    serde_json::from_str(ran.printed()).with_context(|| format!("{line}: {ran:?}"))
}

/// Somebody who signs in with a password, at a shell of their own.
pub(crate) async fn sign_in(server: &Server, email: &str, workspace: &str) -> Result<Shell> {
    sign_in_at(&server.url(), email, workspace).await
}

/// The same for a server that people reach at another address than its own.
pub(crate) async fn sign_in_at(url: &str, email: &str, workspace: &str) -> Result<Shell> {
    let shell = shell()?;
    let line = format!(
        "login --password --server {url} --workspace {workspace} --email {email} --password-file -"
    );
    shell.run_with(&line, PASSWORD).await?.printed();
    Ok(shell)
}

/// A shell that is signed in with a new token, made by whoever is signed in at `by`.
async fn program(server: &Server, by: &Shell, scope: TokenScope) -> Result<(Shell, Ran)> {
    let scope = scope.as_str();
    let made: CreatedApiToken = json(
        by,
        &format!(
            "tokens create --name {scope} --scope {scope} --lifetime week --reach.kind workspace \
             --reach.mcp refused --yes"
        ),
    )
    .await?;
    let shell = shell()?;
    let line = format!("login --server {} --token-file -", server.url());
    let ran = shell.run_with(&line, made.secret.expose()).await?;
    Ok((shell, ran))
}

/// Invites somebody and accepts, at a shell of their own.
async fn invite(server: &Server, by: &Shell, name: &str, role: &str) -> Result<Shell> {
    let line = format!("invites create --label {name} --role {role} --lifetime day --yes");
    let made: CreatedInvite = json(by, &line).await?;
    let (_, secret) = made.link.url.expose().split_once('#').context("a link")?;
    let newcomer = shell()?;
    newcomer.write_secret("password", PASSWORD)?;
    let line = format!(
        "invites accept --server {} --account.kind new --account.with.display-name {name} \
         --account.with.email {name}@example.org --account.with.password-file {} --token-file - --yes",
        server.url(),
        newcomer.path("password").display()
    );
    let joined = newcomer.run_with(&line, secret).await?;
    assert_eq!(joined.code, 0, "{joined:?}");
    sign_in(server, &format!("{name}@example.org"), "family").await
}

pub(crate) fn page_in(space: SpaceId, title: &str) -> String {
    format!(
        "pages create --title {title} --no-icon --order.to last --parent.in space --parent.space-id {}",
        space.0
    )
}

#[tokio::test]
async fn a_new_server_is_set_up_and_filled_from_a_shell() -> Result<()> {
    let db = TestDb::left_at(None).await?;
    let server = Settings::new(&db.url())?.start().await?;
    let first = shell()?;
    first.write_secret("password", PASSWORD)?;
    let claim = format!(
        "session claim-instance --server {} --display-name Ana --email ana@example.org \
         --password-file {} --token-file - --workspace-name Family",
        server.url(),
        first.path("password").display()
    );
    let link = server.setup_token().await?;
    let claimed = first.run_with(&claim, link.expose()).await?;
    assert_eq!(claimed.code, 0, "{claimed:?}");
    let again = first.run_with(&claim, link.expose()).await?;
    assert_eq!(again.code, 6, "{again:?}");

    let ana = sign_in(&server, "ana@example.org", "family").await?;
    let ben = invite(&server, &ana, "ben", "member").await?;
    let cleo = invite(&server, &ana, "cleo", "guest").await?;
    let members: Vec<Member> = json(&ana, "members list").await?;
    let [_, _, guest] = &members[..] else {
        panic!("{members:?}");
    };

    // A space for a group, which the guest is in.
    let group: Group = json(&ana, "groups create --name Cooks").await?;
    let space = "spaces create --name Kitchen --no-icon --no-everyone --yes";
    let space: Space = json(&ana, space).await?;
    let (group, id, user) = (group.id.0, space.id.0, guest.user_id.0);
    let share = format!(
        "spaces set-access {id} --grantee.kind group --grantee.group-id {group} \
         --change.change set --change.level edit --yes"
    );
    ana.run(&share).await?.printed();
    assert_eq!(json::<Vec<Space>>(&cleo, "spaces list").await?, []);
    let join = format!("groups add-member {group} {user} --yes");
    ana.run(&join).await?.printed();
    let hers: Vec<Space> = json(&cleo, "spaces list").await?;
    assert_eq!(hers[0].id, space.id);
    ben.run(&format!("spaces access {id}")).await?.failed(5);

    // She writes, and is gone.
    let soup: Page = json(&cleo, &page_in(space.id, "Soup")).await?;
    ana.run(&format!("members remove {user} --yes"))
        .await?
        .printed();
    cleo.run("pages list-tree").await?.failed(5);
    let left: Page = json(&ana, &format!("pages get {}", soup.node.id.0)).await?;
    assert_eq!(left.node.title.as_str(), "Soup");

    // An account that is disabled is signed out.
    let ben_is = members[1].user_id.0;
    let disable = format!("admin change-account {ben_is} --change disable --yes");
    let disabled: AdminUser = json(&ana, &disable).await?;
    assert!(matches!(disabled.account, AccountStatus::Disabled { .. }));
    ben.run("spaces list").await?.failed(3);

    let last = "workspaces delete --confirm family --yes";
    ana.run(last).await?.printed();
    ana.run("spaces list").await?.failed(5);
    let left: serde_json::Value = json(&ana, "session get").await?;
    assert_eq!(left["me"]["workspaces"], serde_json::json!([]));
    server.stop().await?;
    db.close().await
}

#[tokio::test]
async fn a_workspace_is_managed_with_a_token_and_a_session() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let person = sign_in(&stage.server, &a.owner.email, "a").await?;
    let who = person.run("whoami").await?;
    assert!(who.printed().contains(&a.owner.email), "{who:?}");
    let (admin, said) = program(&stage.server, &person, TokenScope::Admin).await?;
    let said = said.printed();
    assert!(
        said.contains("scope: admin\n") && said.contains("(a)\n"),
        "{said}"
    );

    // Groups and members.
    let group: Group = json(&admin, "groups create --name Parents").await?;
    let (group, member) = (group.id.0, a.member.id.0);
    let add = format!("groups add-member {group} {member} --yes");
    admin.run(&add).await?.printed();
    let groups = admin.run("groups list").await?;
    assert!(groups.printed().contains("Parents"));
    let again = admin.run("groups create --name Parents").await?;
    assert!(again.failed(6).ends_with("(--name)\n"), "{again:?}");
    let members: Vec<Member> = json(&admin, "members list").await?;
    assert_eq!(members.len(), 5);
    let log: AuditPage = json(&admin, "audit list --all").await?;
    let made = |action| log.entries.iter().any(|entry| entry.action == action);
    assert!(made(AuditAction::GroupCreated), "{log:?}");
    let delete = format!("groups delete {group} --yes");
    admin.run(&delete).await?.printed();

    // What each of the two may not do.
    let (reader, _) = program(&stage.server, &person, TokenScope::Read).await?;
    let refused = reader.run("groups create --name Others").await?;
    assert!(
        refused.failed(4).starts_with("ztl: forbidden: "),
        "{refused:?}"
    );
    let refused = reader.run("me list-sessions").await?;
    assert!(
        refused.failed(3).contains("ztl login --password"),
        "{refused:?}"
    );
    person.run("groups list --workspace b").await?.failed(2);

    // A token that is revoked signs its shell out.
    let tokens: Vec<ApiToken> = json(&person, "tokens list").await?;
    let revoked = tokens.iter().find(|it| it.scope == TokenScope::Read);
    let revoke = format!("tokens revoke {} --yes", revoked.context("a token")?.id.0);
    person.run(&revoke).await?.printed();
    reader.run("groups list").await?.failed(3);

    // The session is over on the server as well, not only here.
    let count = "SELECT count(*)::text FROM sessions WHERE user_id = $1::uuid";
    let who = a.owner.id.0.to_string();
    let before = stage.db.texts(count, &[&who]).await?;
    person.run("logout").await?.printed();
    let after = stage.db.texts(count, &[&who]).await?;
    assert_eq!(
        (before, after),
        (vec![Some("2".to_owned())], vec![Some("1".to_owned())])
    );
    person.run("me list-sessions").await?.failed(3);
    stage.end().await
}

#[tokio::test]
async fn no_session_is_left_over_or_lost() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let person = sign_in(&stage.server, &a.member.email, "a").await?;
    person.write_secret("invite", &a.invite_token)?;
    person.write_secret("password", "battery staple")?;
    let (invite, new) = (person.path("invite"), person.path("password"));
    let (invite, new) = (invite.display(), new.display());
    let accept = format!(
        "invites accept --account.kind new --account.with.display-name Newcomer \
         --account.with.email new@example.org --account.with.password-file {new} --token-file {invite} --yes"
    );
    let ran = person.run(&accept).await?;
    assert_eq!(ran.code, 0, "{ran:?}");
    let left =
        "SELECT count(*)::text FROM sessions s JOIN users u ON u.id = s.user_id WHERE u.email = $1";
    let none = vec![Some("0".to_owned())];
    assert_eq!(stage.db.texts(left, &["new@example.org"]).await?, none);

    // The session goes on after a new password.
    let change = format!("me change-password --current-file - --new-file {new}");
    person.run_with(&change, PASSWORD).await?.printed();
    let sessions: Vec<SessionInfo> = json(&person, "me list-sessions").await?;
    assert_eq!(sessions.len(), 1);
    stage.end().await
}

#[tokio::test]
async fn a_page_is_made_moved_shared_trashed_restored_and_deleted() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let person = sign_in(&stage.server, &a.owner.email, "a").await?;
    let guest = sign_in(&stage.server, &a.guest.email, "a").await?;
    let (admin, _) = program(&stage.server, &person, TokenScope::Admin).await?;
    let space = "spaces create --name Kitchen --no-icon --everyone edit --yes";
    let space: Space = json(&admin, space).await?;
    let recipes: Page = json(&admin, &page_in(space.id, "Recipes")).await?;
    let soup: Page = json(&admin, &page_in(space.id, "Soup")).await?;
    let (recipes, soup) = (recipes.node.id.0, soup.node.id.0);
    let tree = admin.run("pages list-tree --all").await?;
    assert!(tree.printed().contains("Soup"), "{tree:?}");

    let moved = format!(
        "pages move {soup} --parent.in page --parent.page-id {recipes} --order.to first --access-change ask"
    );
    json::<Page>(&admin, &moved).await?;
    let title = format!("pages change {soup} --edit set_title --title Broth");
    let title: Page = json(&admin, &title).await?;
    assert_eq!(title.node.title.as_str(), "Broth");
    // Somebody who last saw it as "Soup" does not replace that unseen.
    let late = format!("pages change {soup} --edit set_title --title Stew --expected Soup");
    let late = admin.run(&late).await?;
    assert!(late.failed(6).contains("ztl pages get"), "{late:?}");

    // Sharing asks first, and there is nobody to answer.
    let to = a.guest.id.0;
    let get = format!("pages get {soup}");
    guest.run(&get).await?.failed(5);
    let share = format!(
        "sharing set-page-access {soup} --grantee.kind user --grantee.user-id {to} \
         --change.change set --change.level view"
    );
    let asked = admin.run(&share).await?;
    assert!(asked.failed(2).contains("--yes"), "{asked:?}");
    guest.run(&get).await?.failed(5);
    admin.run(&format!("{share} --yes")).await?.printed();
    let seen: TreePage = json(&guest, "pages list-tree").await?;
    assert!(seen.pages.iter().any(|page| page.id.0 == soup), "{seen:?}");
    assert!(seen.pages.iter().all(|page| page.id.0 != recipes));
    let title = format!("pages change {soup} --edit set_title --title Mine");
    guest.run(&title).await?.failed(4);

    let restrict = format!("sharing restrict-page {soup} --keep only_me --yes");
    admin.run(&restrict).await?.printed();
    guest.run(&get).await?.failed(5);
    let access: PageSharing = json(&admin, &format!("sharing page-access {soup}")).await?;
    assert_eq!(access.mode, SharingMode::Restricted);
    let inherit = format!("sharing inherit-page-access {soup} --yes");
    admin.run(&inherit).await?.printed();

    admin.run(&format!("pages trash {soup}")).await?.printed();
    let trash = admin.run("pages list-trashed").await?;
    assert!(trash.printed().contains("Broth"), "{trash:?}");
    let restore = format!("pages restore {soup} --to original");
    json::<Page>(&admin, &restore).await?;
    let again = admin.run(&restore).await?;
    assert_eq!(again.code, 6, "{again:?}");
    let trash = admin.run("pages list-trashed").await?;
    assert!(!trash.printed().contains("Broth"), "{trash:?}");

    // A token that writes does not share.
    let (writer, _) = program(&stage.server, &person, TokenScope::Write).await?;
    writer.run(&format!("{share} --yes")).await?.failed(4);
    json::<Page>(&writer, &page_in(space.id, "Bread")).await?;

    admin.run(&format!("pages trash {soup}")).await?.printed();
    let delete = format!("pages delete {soup} --yes");
    admin.run(&delete).await?.printed();
    admin.run(&get).await?.failed(5);
    stage.end().await
}

#[tokio::test]
async fn two_shells_at_once_do_not_get_into_each_others_way() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, b) = (&stage.world.a, &stage.world.b);
    let url = stage.server.url();
    // One home folder. Somebody signs in to two workspaces in two windows at the same moment.
    let home = shell()?;
    let both = &stage.world.both;
    let secret_a = a.api_token(&stage.db, both, TokenScope::Write).await?;
    let secret_b = b.api_token(&stage.db, both, TokenScope::Read).await?;
    let line = |profile: &str| format!("login --profile {profile} --server {url} --token-file -");
    let (in_a, in_b) = (line("a"), line("b"));
    let (in_a, in_b) = tokio::try_join!(
        home.run_with(&in_a, &secret_a),
        home.run_with(&in_b, &secret_b)
    )?;
    assert_eq!((in_a.code, in_b.code), (0, 0), "{in_a:?} {in_b:?}");
    let of_a: WorkspaceSummary = json(&home, "workspaces get --profile a").await?;
    let of_b: WorkspaceSummary = json(&home, "workspaces get --profile b").await?;
    assert_eq!((of_a.id, of_b.id), (a.id, b.id));

    // Both windows write, and everything arrives once and in one place.
    let window = async |name: &str| {
        for number in 0..5 {
            let page = page_in(stage.pages.team.id, &format!("Z-{name}-{number}"));
            json::<Page>(&home, &format!("{page} --profile a")).await?;
        }
        anyhow::Ok(())
    };
    tokio::try_join!(window("one"), window("two"))?;
    let tree: TreePage = json(&home, "pages list-tree --profile a").await?;
    let written = |page: &&zettel_api::PageNode| page.title.as_str().starts_with("Z-");
    let written: Vec<_> = tree.pages.iter().filter(written).collect();
    let mut places: Vec<_> = written.iter().map(|page| &page.position).collect();
    places.sort();
    places.dedup();
    assert_eq!((written.len(), places.len()), (10, 10), "{written:?}");
    stage.end().await
}
