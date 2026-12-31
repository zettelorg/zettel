//! Another secret key for a server that has sealed something of each kind: an admin puts the old key beside the new one, the
//! server is killed while it seals everything again, and in the end the old key is taken away. Nobody notices any of it.

use anyhow::{Context as _, Result, ensure};
use serde_json::json;
use zettel_ai_mock::{KEY as PROVIDER_KEY, MODEL, MockModels};
use zettel_api::{
    AiCheck, AiConnection, AiConnectionId, AiKeyState, AiModelResult, CreatedPublicLink,
    PublicReach, ShownAddress,
};
use zettel_e2e::{Person, Provider, Settings, Stage, until};

use super::assistant::{connection, paid};
use super::public::{make, secret, shown};
use super::sso_in_step::{
    KEY as OLD, everybody_was_asked_about, signs_in, six_minutes_later, stage,
};

const NEW: &str = "1f6b0c2e94d7583aa1b8f03d6c5e72498e0da3f7615bc92847e3d0a6f19c5b82";
/// Of nobody.
const WRONG: &str = "c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00";

const LINKS: usize = 4;
/// So many of them are sealed again before the server is held up.
const BEFORE_THE_DOOR: usize = 2;

/// The statement that would seal the next link again waits at the door.
const GATE: [&str; 3] = [
    "CREATE SEQUENCE sealed_again",
    "CREATE FUNCTION wait_at_link() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
       IF nextval('sealed_again') > 2 THEN PERFORM wait_at_door(); END IF;
       RETURN NEW;
     END $$",
    "CREATE TRIGGER gate BEFORE UPDATE OF address_sealed ON public_links FOR EACH ROW EXECUTE FUNCTION wait_at_link()",
];

/// What everybody has on the server.
struct Sealed {
    stage: Stage,
    provider: Provider,
    models: MockModels,
    connection: AiConnectionId,
    links: Vec<CreatedPublicLink>,
}

impl Sealed {
    async fn new() -> Result<Self> {
        let (stage, provider) = stage(&["sam:cooks"]).await?;
        signs_in(&stage, &provider, "sam").await?;
        let models = MockModels::start().await?;
        let root = Person::signed_in(stage.server.url(), &stage.world.instance_admin)?;
        let wanted = paid(&models, json!({ "change": "set", "key": PROVIDER_KEY }));
        let added = root.call("add_assistant_connection", &[]).body(&wanted);
        let connection = added.get::<AiConnection>().await?.id;
        let owner = stage.member(&stage.world.a.owner)?;
        let mut links = Vec::new();
        for _ in 0..LINKS {
            links.push(make(&owner, stage.pages.root, PublicReach::Page).await?);
        }
        Ok(Self {
            stage,
            provider,
            models,
            connection,
            links,
        })
    }

    /// The address of each link, the key of the provider, and what the sign-in provider is asked with: all of it opens.
    async fn everything_works(&self) -> Result<()> {
        let stage = &self.stage;
        let owner = stage.member(&stage.world.a.owner)?;
        for link in &self.links {
            let again = shown(&owner, stage.pages.root, &link.link).await?;
            let ShownAddress::Address { address } = again else {
                anyhow::bail!("an address does not open");
            };
            ensure!(address.expose() == link.address.expose(), "another one");
            let visitor = Person::stranger(stage.server.url())?;
            let visit = visitor.call("open_public_link", &[&secret(&address)?]);
            visit.get::<zettel_api::PublicPage>().await?;
        }
        let root = Person::signed_in(stage.server.url(), &stage.world.instance_admin)?;
        ensure!(connection(&root).await?.key != AiKeyState::Unreadable);
        let check = root.call("start_assistant_check", &[&self.connection]);
        check.body(&json!({ "model": MODEL })).done().await?;
        until("the check is over", async || {
            Ok(connection(&root).await?.check != AiCheck::Running)
        })
        .await?;
        let checked = connection(&root).await?.check;
        let AiCheck::Done {
            model: Some(model), ..
        } = &checked
        else {
            anyhow::bail!("{checked:?}");
        };
        // The provider refuses every other key.
        ensure!(
            matches!(model.result, AiModelResult::Answered { .. }),
            "{checked:?}"
        );
        six_minutes_later(&stage.db).await?;
        everybody_was_asked_about(&stage.db).await
    }

    /// Every sealed address, as it is in the database.
    async fn rows(&self) -> Result<Vec<Option<String>>> {
        let sql = "SELECT id || encode(address_sealed, 'hex') FROM public_links
                    WHERE address_sealed IS NOT NULL ORDER BY id";
        self.stage.db.texts(sql, &[]).await
    }

    async fn stop(&mut self) -> Result<()> {
        self.stage.server.terminate()?;
        self.stage.server.ends().await.map(drop)
    }

    async fn restart(&mut self, settings: &Settings) -> Result<()> {
        self.stop().await?;
        self.stage.server = settings.clone().start().await?;
        Ok(())
    }
}

/// What `zettel verify` says of the old key.
async fn verified(settings: &Settings, says: &str) -> Result<()> {
    let ran = settings.run(&["verify"]).await?;
    ensure!(ran.code == 0 && ran.out.contains(says), "{ran:?}");
    for key in [OLD, NEW] {
        ensure!(!ran.out.contains(key) && !ran.err.contains(key));
    }
    Ok(())
}

#[tokio::test]
async fn a_secret_key_is_changed_and_nobody_notices() -> Result<()> {
    let mut it = Sealed::new().await?;
    let settings = it.stage.server.settings().clone();
    let both = settings.clone().set("ZETTEL_SECRET_KEY", NEW);
    let alone = both.clone();
    let both = both.set("ZETTEL_SECRET_KEY_BEFORE", OLD);
    let before = it.rows().await?;
    ensure!(before.len() == LINKS, "{before:?}");

    // A typing error, or the key of another server. It is told at once, and nothing has changed.
    let wrong = both.clone().set("ZETTEL_SECRET_KEY_BEFORE", WRONG);
    it.stop().await?;
    let ran = wrong.run(&[]).await?;
    ensure!(
        ran.code == 1
            && ran
                .err
                .contains("ZETTEL_SECRET_KEY_BEFORE opens nothing here")
            && !ran.err.contains(WRONG),
        "{ran:?}"
    );
    ensure!(it.rows().await? == before, "something was written");

    // The server is held up in the middle, and everybody goes on.
    let db = &it.stage.db;
    db.install_door().await?;
    for sql in GATE {
        db.run(sql, &[]).await?;
    }
    db.shut_door().await?;
    it.stage.server = both.clone().start().await?;
    it.stage.db.until_at_door(1).await?;
    let changed = |now: &[Option<String>]| now.iter().filter(|row| !before.contains(row)).count();
    ensure!(changed(&it.rows().await?) == BEFORE_THE_DOOR);
    let owner = it.stage.member(&it.stage.world.a.owner)?;
    for link in &it.links {
        let again = shown(&owner, it.stage.pages.root, &link.link).await?;
        ensure!(matches!(again, ShownAddress::Address { .. }), "{again:?}");
    }
    verified(&both, "Sealed with a key of ZETTEL_SECRET_KEY_BEFORE: 3.").await?;

    // Then it is killed. What it had asked Postgres for may still be done.
    it.stage.server.kill().await?;
    it.stage.db.open_door().await?;
    it.stage
        .db
        .run("DROP TRIGGER gate ON public_links", &[])
        .await?;
    it.stage.server = both.clone().start().await?;
    it.stage
        .server
        .says("ZETTEL_SECRET_KEY_BEFORE can go")
        .await?;
    let after = it.rows().await?;
    ensure!(changed(&after) == LINKS, "{after:?}");
    verified(
        &both,
        "Sealed with a key of ZETTEL_SECRET_KEY_BEFORE: nothing. That variable can go.",
    )
    .await?;
    it.everything_works().await?;

    // The next start says so once more and does nothing. Then the old key goes.
    it.restart(&both).await?;
    it.stage
        .server
        .says("ZETTEL_SECRET_KEY_BEFORE can go")
        .await?;
    it.restart(&alone).await?;
    ensure!(it.rows().await? == after, "it was sealed once more");
    it.everything_works().await?;
    verified(
        &alone,
        "Addresses of public links, sealed: 4. All of them open.",
    )
    .await?;
    let log = it.stage.server.log();
    for key in [OLD, NEW, PROVIDER_KEY] {
        ensure!(!log.contains(key), "a key is in the log");
    }
    let last = it.links.first().context("no link")?;
    ensure!(!log.contains(last.address.expose()));
    drop((it.provider, it.models));
    it.stage.end().await
}

/// Somebody changes the key and says nothing of the old one, at the first start of a server that writes down which keys it has
/// had. It says what is closed, and nothing is lost by it: with the old key back, everything opens.
#[tokio::test]
async fn a_key_that_is_changed_without_a_word_takes_nothing() -> Result<()> {
    let mut it = Sealed::new().await?;
    let settings = it.stage.server.settings().clone();
    let before = it.rows().await?;
    it.stop().await?;
    it.stage.db.run("DELETE FROM secret_keys", &[]).await?;
    let another = settings.clone().set("ZETTEL_SECRET_KEY", WRONG);
    it.stage.server = another.start().await?;
    it.stage
        .server
        .says("sealed with a key that is not set here")
        .await?;
    six_minutes_later(&it.stage.db).await?;
    let aside = "SELECT subject FROM sso_refresh_tokens WHERE closed_at IS NOT NULL";
    until("the token is set aside", async || {
        Ok(it.stage.db.texts(aside, &[]).await?.len() == 1)
    })
    .await?;
    it.restart(&settings).await?;
    ensure!(it.rows().await? == before, "something was written");
    it.everything_works().await?;
    drop((it.provider, it.models));
    it.stage.end().await
}
