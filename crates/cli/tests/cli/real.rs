//! One way through a workspace, with the real server and its database.

use std::net::SocketAddr;

use anyhow::{Context as _, Result};
use serde_json::Value;
use tokio::net::TcpListener;
use tokio::task::JoinSet;
use zettel_server::{AppState, Config, PublicUrl, Redacted};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Fixture, PASSWORD, World};

use crate::support::{Home, Ran};

struct Real {
    address: String,
    db: TestDb,
    world: World,
    state: AppState,
    serving: JoinSet<std::io::Result<()>>,
}

impl Real {
    async fn start() -> Result<Self> {
        let db = TestDb::new().await?;
        let world = World::create(&db).await?;
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = format!("http://{}", listener.local_addr()?);
        let config = Config {
            // What `ztl` says it comes from has to be this.
            public_url: PublicUrl::parse(&address)?,
            database_url: Redacted::new(db.url()),
            ..Config::for_tests()
        };
        let state = AppState::connect(config).await?;
        let app = zettel_server::router(state.clone());
        let app = app.into_make_service_with_connect_info::<SocketAddr>();
        let mut serving = JoinSet::new();
        serving.spawn(async move { axum::serve(listener, app).await });
        Ok(Self {
            address,
            db,
            world,
            state,
            serving,
        })
    }

    fn workspace(&self) -> &Fixture {
        &self.world.a
    }

    /// Somebody with the profile `home`, signed in with a password.
    async fn signed_in(&self, email: &str) -> Home {
        let home = Home::new();
        let line = format!(
            "login --password --server {} --workspace a --email {email} --password-file -",
            self.address
        );
        home.run_with(&line, PASSWORD).await.printed();
        home
    }

    async fn stop(mut self) -> Result<()> {
        self.serving.shutdown().await;
        self.state.db().close().await;
        self.db.close().await
    }
}

/// Runs a command and reads its JSON.
async fn json(home: &Home, line: &str) -> Value {
    let ran = home.run(&format!("{line} -o json")).await;
    serde_json::from_str(ran.printed()).unwrap_or_else(|error| panic!("{line}: {error}: {ran:?}"))
}

fn id(value: &Value) -> String {
    // A page has it in its node.
    let id = value["id"].as_str().or(value["node"]["id"].as_str());
    id.unwrap_or_else(|| panic!("no id in {value}")).to_owned()
}

/// Makes a token with the session of `home`, and signs somebody else in with it.
async fn program(real: &Real, home: &Home, scope: &str) -> (Home, Ran) {
    let line = format!(
        "tokens create --name {scope} --scope {scope} --lifetime week --reach.kind workspace \
         --reach.mcp refused --yes"
    );
    let made = json(home, &line).await;
    let program = Home::new();
    let line = format!("login --server {} --token-file -", real.address);
    let ran = program
        .run_with(&line, made["secret"].as_str().unwrap())
        .await;
    (program, ran)
}

#[tokio::test]
async fn a_workspace_is_managed_with_a_token_and_a_session() -> Result<()> {
    let real = Real::start().await?;
    let owner = &real.workspace().owner;
    let person = real.signed_in(&owner.email).await;
    let known = json(&person, "whoami").await;
    assert_eq!(known["session"]["email"], owner.email.as_str());
    let (admin, said) = program(&real, &person, "admin").await;
    let said = said.printed();
    assert!(
        said.contains("scope: admin\n") && said.contains("(a)\n"),
        "{said}"
    );

    // Groups and members.
    let group = id(&json(&admin, "groups create --name Parents").await);
    let guest = real.workspace().member.id.0;
    admin
        .run(&format!("groups add-member {group} {guest} --yes"))
        .await
        .printed();
    assert!(admin.run("groups list").await.printed().contains("Parents"));
    let again = admin.run("groups create --name Parents").await;
    assert!(again.failed(6).ends_with("(--name)\n"), "{again:?}");
    let members = json(&admin, "members list").await;
    assert!(members.as_array().context("a list")?.len() >= 4);
    let log = json(&admin, "audit list --all").await;
    let actions: Vec<_> = log["entries"]
        .as_array()
        .context("entries")?
        .iter()
        .collect();
    assert!(
        actions.iter().any(|it| it["action"] == "group_created"),
        "{log}"
    );
    admin
        .run(&format!("groups delete {group} --yes"))
        .await
        .printed();

    // What each of the two may not do.
    let (reader, _) = program(&real, &person, "read").await;
    let refused = reader.run("groups create --name Others").await;
    assert!(
        refused.failed(4).starts_with("ztl: forbidden: "),
        "{refused:?}"
    );
    let refused = reader.run("me list-sessions").await;
    assert!(
        refused.failed(3).contains("ztl login --password"),
        "{refused:?}"
    );
    person.run("me list-sessions").await.printed();
    person.run("groups list --workspace b").await.failed(2);

    // The session is over on the server as well, not only here.
    let count = "SELECT count(*)::text FROM sessions WHERE user_id = $1::uuid";
    let who = owner.id.0.to_string();
    let before = real.db.texts(count, &[&who]).await?;
    person.run("logout").await.printed();
    let after = real.db.texts(count, &[&who]).await?;
    assert_eq!(
        (before, after),
        (vec![Some("2".to_owned())], vec![Some("1".to_owned())])
    );
    person.run("me list-sessions").await.failed(3);
    real.stop().await
}

#[tokio::test]
async fn no_session_is_left_over_or_lost() -> Result<()> {
    let real = Real::start().await?;
    let member = &real.workspace().member;
    let person = real.signed_in(&member.email).await;
    person.write("invite", &real.workspace().invite_token);
    person.write("password", "battery staple");
    let (invite, new) = (person.path("invite"), person.path("password"));
    let (invite, new) = (invite.display(), new.display());
    let accept = format!(
        "invites accept --account.kind new --account.with.display-name Newcomer \
         --account.with.email new@example.org --account.with.password-file {new} --token-file {invite} --yes"
    );
    let ran = person.run(&accept).await;
    assert_eq!(ran.code, 0, "{ran:?}");
    let left =
        "SELECT count(*)::text FROM sessions s JOIN users u ON u.id = s.user_id WHERE u.email = $1";
    let none = vec![Some("0".to_owned())];
    assert_eq!(real.db.texts(left, &["new@example.org"]).await?, none);

    // The session goes on after a new password.
    let change = format!("me change-password --current-file - --new-file {new}");
    person.run_with(&change, PASSWORD).await.printed();
    let sessions = json(&person, "me list-sessions").await;
    assert_eq!(sessions.as_array().map(Vec::len), Some(1));
    real.stop().await
}

#[tokio::test]
async fn a_page_is_made_moved_trashed_restored_and_shared() -> Result<()> {
    let real = Real::start().await?;
    let person = real.signed_in(&real.workspace().owner.email).await;
    let (admin, _) = program(&real, &person, "admin").await;
    let space = id(&json(
        &admin,
        "spaces create --name Kitchen --no-icon --everyone edit --yes",
    )
    .await);
    let make = |title: &str| {
        format!(
            "pages create --title {title} --no-icon --order.to last --parent.in space --parent.space-id {space}"
        )
    };
    let recipes = id(&json(&admin, &make("Recipes")).await);
    let soup = id(&json(&admin, &make("Soup")).await);
    assert!(
        admin
            .run("pages list-tree --all")
            .await
            .printed()
            .contains("Soup")
    );

    let moved = format!(
        "pages move {soup} --parent.in page --parent.page-id {recipes} --order.to first --access-change ask"
    );
    json(&admin, &moved).await;
    let title = format!("pages change {soup} --edit set_title --title Broth");
    assert_eq!(json(&admin, &title).await["node"]["title"], "Broth");
    // Somebody who last saw it as "Soup" does not replace that unseen.
    let late = format!("pages change {soup} --edit set_title --title Stew --expected Soup");
    let late = admin.run(&late).await;
    assert!(late.failed(6).contains("ztl pages get"), "{late:?}");

    admin.run(&format!("pages trash {soup}")).await.printed();
    assert!(
        admin
            .run("pages list-trashed")
            .await
            .printed()
            .contains("Broth")
    );
    json(&admin, &format!("pages restore {soup} --to original")).await;
    let trash = admin.run("pages list-trashed").await;
    assert_eq!((trash.code, trash.out.as_str()), (0, ""), "{trash:?}");

    let member = real.workspace().guest.id.0;
    let share = format!(
        "sharing set-page-access {soup} --grantee.kind user --grantee.user-id {member} \
         --change.change set --change.level view"
    );
    assert!(admin.run(&share).await.failed(2).contains("--yes"));
    admin.run(&format!("{share} --yes")).await.printed();
    let access = admin.run(&format!("sharing page-access {soup}")).await;
    assert!(access.printed().contains(&member.to_string()), "{access:?}");
    json(&admin, &format!("pages audience {soup}")).await;

    // A token that writes does not share.
    let (writer, _) = program(&real, &person, "write").await;
    writer.run(&format!("{share} --yes")).await.failed(4);
    json(&writer, &make("Bread")).await;

    admin.run(&format!("pages trash {soup}")).await.printed();
    admin
        .run(&format!("pages delete {soup} --yes"))
        .await
        .printed();
    admin.run(&format!("pages get {soup}")).await.failed(5);
    real.stop().await
}
