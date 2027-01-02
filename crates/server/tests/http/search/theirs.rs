//! Search by meaning with a model that an admin of the server has chosen: from the trial to what people find.

use std::sync::Arc;

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_ai_mock::{KEY, MEANING, Misbehaviour, MockModels};
use zettel_api::{
    AiConnection, AiPlace, MeaningFit, MeaningInfo, MeaningOverview, MeaningReading, MeaningState,
    MeaningTrial, MeaningTrialId, MeaningUnfit, PageId, SearchHit, SearchResponse, SessionState,
};
use zettel_db::Db;
use zettel_embed_mock::MockModel;
use zettel_server::{Config, Cpu, Meaning, Search};
use zettel_test_support::fixtures::{Actor, AssistantWorld};
use zettel_test_support::until;

use super::{Library, query, with};
use crate::support::{App, config};
use crate::tenancy::{send, uri};

const ADMIN: &str = "/api/admin/meaning";

struct Home {
    library: Library,
    provider: MockModels,
    meaning: Meaning,
    connection: AiConnection,
}

impl Home {
    async fn new(mut library: Library, config: &Config) -> Result<Self> {
        let db = Db::from_pool(library.db.pool().clone());
        let search = Search::in_memory(db.clone(), Cpu::default());
        let model = Arc::new(MockModel::new());
        let meaning = Meaning::for_tests_with(db.clone(), Cpu::default(), model, config);
        library.app = App::with_search(&db, &search, &meaning);
        let provider = MockModels::start().await?;
        provider.mean_the_same(&["automobile", "vehicle"]);
        let input = json!({
            "name": "Models", "provider": "compatible", "address": provider.address(),
            "key": { "change": "set", "key": KEY }, "models": [],
            "reach": { "to": "made_by_admins" },
            "person_daily_tokens": 1_000, "workspace_daily_tokens": 1_000,
        });
        let root = &library.world.instance_admin;
        let at = "/api/admin/assistant/connections";
        let connection = send(&library.app, root, Method::POST, at, input).await?;
        Ok(Self {
            connection: connection.json()?,
            library,
            provider,
            meaning,
        })
    }

    async fn ask(&self, method: Method, at: &str, body: Value) -> Result<crate::support::Answer> {
        let root = &self.library.world.instance_admin;
        send(&self.library.app, root, method, at, body).await
    }

    /// Asks for something, and goes away while it is being stored.
    async fn ask_and_go(&self, who: &Actor, method: Method, at: &str, body: Value) -> Result<()> {
        let db = &self.library.db;
        db.shut_door().await?;
        tokio::select! {
            answer = send(&self.library.app, who, method, at, body) => anyhow::bail!("{:?}", answer?.status),
            there = db.until_at_door(1) => there?,
        }
        db.open_door().await
    }

    async fn overview(&self) -> Result<MeaningOverview> {
        self.ask(Method::GET, ADMIN, Value::Null).await?.json()
    }

    async fn try_model(&self) -> Result<MeaningTrial> {
        self.try_over(&self.connection).await
    }

    async fn try_over(&self, connection: &AiConnection) -> Result<MeaningTrial> {
        let input = json!({ "connection_id": connection.id, "model": MEANING });
        let begun = self
            .ask(Method::POST, &format!("{ADMIN}/trial"), input)
            .await?;
        let begun: MeaningOverview = begun.json()?;
        assert!(
            matches!(begun.trial, MeaningTrial::Running { .. }),
            "{begun:?}"
        );
        until("the model was tried", async || {
            let trial = self.overview().await?.trial;
            Ok(!matches!(trial, MeaningTrial::Running { .. }))
        })
        .await?;
        Ok(self.overview().await?.trial)
    }

    /// Yes to what this trial has found, as it was shown.
    fn yes(&self, trial: &MeaningTrial) -> Value {
        let MeaningTrial::Fit { fit, .. } = trial else {
            return Value::Null;
        };
        json!({ "reader": "tried", "trial_id": fit.id, "origin": fit.model.destination.origin })
    }

    /// The marks of the models that have read something.
    async fn models(&self) -> Result<Vec<Option<String>>> {
        let marks = "SELECT DISTINCT encode(made_by, 'hex') FROM page_meaning ORDER BY 1";
        self.library.db.texts(marks, &[]).await
    }

    /// Whether the app is told that another computer reads the pages.
    async fn is_searched_elsewhere(&self) -> Result<bool> {
        let session = self.ask(Method::GET, "/api/session", Value::Null).await?;
        let SessionState::Authenticated { me } = session.json()? else {
            anyhow::bail!("nobody is signed in");
        };
        Ok(me.searched_elsewhere)
    }

    async fn until_ready(&self) -> Result<()> {
        until("it has read everything", async || {
            Ok(self.overview().await?.reading == MeaningReading::Ready)
        })
        .await
    }

    async fn info(&self, who: &Actor) -> Result<MeaningInfo> {
        let at = uri(&self.library.world.a, "/search/meaning");
        send(&self.library.app, who, Method::GET, &at, Value::Null)
            .await?
            .json()
    }

    async fn similar(
        &self,
        text: &str,
        is_there: impl Fn(&SearchResponse) -> bool,
    ) -> Result<SearchResponse> {
        let search = with(query(text), &json!({ "typing": "complete" }));
        let owner = &self.library.world.a.owner;
        self.library.until(owner, &search, is_there).await
    }

    async fn close(self) -> Result<()> {
        self.meaning.stop().await;
        self.library.close().await
    }
}

fn ids(hits: &[SearchHit]) -> Vec<PageId> {
    hits.iter().map(|hit| hit.id).collect()
}

#[tokio::test]
async fn an_admin_of_the_server_tries_a_model_and_has_it_read_the_pages() -> Result<()> {
    let library = Library::new().await?;
    let (team, empty) = (library.pages.team, library.pages.empty);
    AssistantWorld::open(&library.db, team.id).await?;
    let open = library
        .page(team.top(), "Repairs", &["The automobile is there."])
        .await?;
    let secret = "An automobile nobody knows of.";
    library.page(empty.top(), "Hidden", &[secret]).await?;
    let home = Home::new(library, &config()).await?;
    let before = home.overview().await?;
    assert!(before.model.is_none() && before.others_allowed);
    assert_eq!(before.trial, MeaningTrial::Never);
    let guest = &home.library.world.a.guest;
    let nowhere = home.info(guest).await?;
    assert_eq!(nowhere, MeaningInfo::ThisServer);

    // Nobody chooses what was not tried.
    let there = json!({
        "reader": "tried", "trial_id": MeaningTrialId::generate(),
        "origin": home.connection.destination.origin,
    });
    let refused = home.ask(Method::PUT, ADMIN, there).await?;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    let trial = home.try_model().await?;
    let yes = home.yes(&trial);
    let MeaningTrial::Fit {
        fit,
        fewer: None,
        built_in_found,
    } = trial
    else {
        anyhow::bail!("it is of no use: {:?}", home.overview().await?);
    };
    let MeaningFit { model, found, .. } = *fit;
    assert!(
        found.right >= 10 && found.wrong < found.unanswered / 2,
        "{found:?}"
    );
    assert!(built_in_found.right > 0);
    assert_eq!(model.destination.place, AiPlace::OwnNetwork);

    home.provider.hold();
    let chosen = home.ask(Method::PUT, ADMIN, yes).await?;
    let chosen: MeaningOverview = chosen.json()?;
    assert_eq!(chosen.model.as_ref(), Some(&model));
    assert!(home.is_searched_elsewhere().await?);
    // It has read nothing yet, however much the one before has.
    assert_ne!(home.overview().await?.reading, MeaningReading::Ready);
    home.provider.let_go_of_all();
    home.until_ready().await?;

    // What is in a closed space is found by its words alone, also by whoever can open it.
    let answer = home
        .similar("which vehicle", |it| it.meaning == MeaningState::Ready)
        .await?;
    assert_eq!(ids(&answer.similar), [open]);
    let sent: String = home
        .provider
        .got()
        .iter()
        .map(|it| it.body.to_string())
        .collect();
    assert!(sent.contains("The automobile is there.") && !sent.contains(secret));
    let member = &home.library.world.a.member;
    let info = home.info(member).await?;
    let MeaningInfo::AnotherComputer {
        destination,
        model: name,
    } = info
    else {
        anyhow::bail!("{info:?}");
    };
    assert_eq!((destination, name.as_str()), (model.destination, MEANING));
    // A guest is told that it goes out, and nothing of the network that it goes to.
    let info = home.info(guest).await?;
    assert_eq!(info, MeaningInfo::AnotherComputerUntold);

    // It is away: words are found as ever, and the admin sees why.
    home.provider.misbehave(Misbehaviour::Refuse(429));
    let answer = home
        .similar("which automobile", |it| it.meaning == MeaningState::Busy)
        .await?;
    assert!(ids(&answer.items).contains(&open) && answer.similar.is_empty());
    let trouble = home.overview().await?.trouble;
    trouble.context("nobody is told")?;

    let back = home
        .ask(Method::PUT, ADMIN, json!({ "reader": "built_in" }))
        .await?;
    let back: MeaningOverview = back.json()?;
    assert!(back.model.is_none());
    assert_eq!(home.info(guest).await?, MeaningInfo::ThisServer);
    assert!(!home.is_searched_elsewhere().await?);
    home.close().await
}

#[tokio::test]
async fn a_model_that_is_of_no_use_is_not_chosen() -> Result<()> {
    let home = Home::new(Library::new().await?, &config()).await?;
    home.provider.mean_nothing();
    let MeaningTrial::Unfit { reason, .. } = home.try_model().await? else {
        anyhow::bail!("it is of use");
    };
    assert!(
        matches!(
            reason,
            MeaningUnfit::TellsNothingApart | MeaningUnfit::TooFewRight { .. }
        ),
        "{reason:?}"
    );
    assert!(home.overview().await?.model.is_none());
    home.close().await
}

/// Two admins: one reads where the text goes and says yes, while the other one has the connection lead somewhere else, and tries
/// the model of the same name there.
#[tokio::test]
async fn a_yes_is_for_the_address_that_was_shown() -> Result<()> {
    let home = Home::new(Library::new().await?, &config()).await?;
    let shown = home.try_model().await?;
    let yes = home.yes(&shown);
    let other = MockModels::start_without_a_key().await?;
    let moved = json!({
        "name": "Models", "provider": "compatible", "address": other.address(),
        "key": { "change": "none" }, "models": [], "reach": { "to": "made_by_admins" },
        "person_daily_tokens": 1_000, "workspace_daily_tokens": 1_000,
    });
    let at = format!("/api/admin/assistant/connections/{}", home.connection.id.0);
    let moved = home.ask(Method::PUT, &at, moved).await?;
    assert_eq!(moved.status, StatusCode::OK);
    for is_tried_again in [false, true] {
        if is_tried_again {
            let again = home.try_model().await?;
            assert!(matches!(again, MeaningTrial::Fit { .. }), "{again:?}");
            // The new trial, and the old address.
            let mut mixed = home.yes(&again);
            mixed["origin"] = yes["origin"].clone();
            let refused = home.ask(Method::PUT, ADMIN, mixed).await?;
            assert_eq!(refused.status, StatusCode::CONFLICT);
        }
        let refused = home.ask(Method::PUT, ADMIN, yes.clone()).await?;
        assert_eq!(refused.status, StatusCode::CONFLICT, "{is_tried_again}");
        assert!(home.overview().await?.model.is_none());
    }
    home.close().await
}

/// Somebody closes the tab at the moment when it is stored. Nobody gets the answer, and the server follows all the same.
#[tokio::test]
async fn what_is_stored_is_followed_also_if_nobody_waits_for_the_answer() -> Result<()> {
    let library = Library::new().await?;
    AssistantWorld::open(&library.db, library.pages.team.id).await?;
    let empty = library.pages.empty;
    let text = "An automobile nobody knows of.";
    library.page(empty.top(), "Hidden", &[text]).await?;
    let home = Home::new(library, &config()).await?;
    let (db, world) = (&home.library.db, &home.library.world);
    db.install_door().await?;
    for sql in [
        "CREATE FUNCTION at_the_end() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM wait_at_door(); RETURN NULL; END $$",
        "CREATE CONSTRAINT TRIGGER at_the_end AFTER INSERT ON instance_audit_log
           DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION at_the_end()",
        "CREATE CONSTRAINT TRIGGER at_the_end AFTER UPDATE ON spaces
           DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION at_the_end()",
    ] {
        db.run(sql, &[]).await?;
    }
    until("the model of the server has read everything", async || {
        Ok(home.models().await?.len() == 1 && home.meaning.is_settled())
    })
    .await?;
    let (root, of_the_server) = (&world.instance_admin, home.models().await?);
    let only_the_new_one = async || {
        until("only the new one is left", async || {
            let models = home.models().await?;
            Ok(models.len() == 1 && models != of_the_server)
        })
        .await
    };
    let only_that_of_the_server = async || {
        until("the one of the server reads", async || {
            Ok(home.models().await? == of_the_server)
        })
        .await
    };

    let yes = home.yes(&home.try_model().await?);
    home.ask_and_go(root, Method::PUT, ADMIN, yes).await?;
    only_the_new_one().await?;
    let at = uri(&world.a, &format!("/spaces/{}/assistant", empty.id.0));
    let open = json!({ "assistant": "open" });
    home.ask_and_go(&world.a.owner, Method::PUT, &at, open)
        .await?;
    until("the space that was opened is read", async || {
        let got = home.provider.got();
        Ok(got.iter().any(|it| it.body.to_string().contains(text)))
    })
    .await?;

    let other = MockModels::start_without_a_key().await?;
    let moved = json!({
        "name": "Models", "provider": "compatible", "address": other.address(),
        "key": { "change": "none" }, "models": [], "reach": { "to": "made_by_admins" },
        "person_daily_tokens": 1_000, "workspace_daily_tokens": 1_000,
    });
    let at = format!("/api/admin/assistant/connections/{}", home.connection.id.0);
    home.ask_and_go(root, Method::PUT, &at, moved).await?;
    only_that_of_the_server().await?;

    let yes = home.yes(&home.try_model().await?);
    home.ask(Method::PUT, ADMIN, yes).await?;
    only_the_new_one().await?;
    home.ask_and_go(root, Method::DELETE, &at, Value::Null)
        .await?;
    only_that_of_the_server().await?;
    home.close().await
}

/// One model is away, so an admin has chosen another one, which has not been asked anything yet.
#[tokio::test]
async fn the_trouble_of_the_model_before_is_not_that_of_the_new_one() -> Result<()> {
    let home = Home::new(Library::new().await?, &config()).await?;
    AssistantWorld::open(&home.library.db, home.library.pages.team.id).await?;
    let first = home.yes(&home.try_model().await?);
    home.ask(Method::PUT, ADMIN, first).await?;
    home.until_ready().await?;
    let other = MockModels::start_without_a_key().await?;
    let input = json!({
        "name": "Others", "provider": "compatible", "address": other.address(),
        "key": { "change": "none" }, "models": [], "reach": { "to": "made_by_admins" },
        "person_daily_tokens": 1_000, "workspace_daily_tokens": 1_000,
    });
    let at = "/api/admin/assistant/connections";
    let connection: AiConnection = home.ask(Method::POST, at, input).await?.json()?;
    let another = home.yes(&home.try_over(&connection).await?);
    home.provider.misbehave(Misbehaviour::Refuse(429));
    home.similar("which automobile", |it| it.meaning == MeaningState::Busy)
        .await?;
    assert!(home.overview().await?.trouble.is_some());
    let chosen = home.ask(Method::PUT, ADMIN, another).await?;
    let chosen: MeaningOverview = chosen.json()?;
    let model = chosen.model.context("none was chosen")?;
    assert_eq!(model.connection_id, connection.id);
    assert_eq!(chosen.trouble, None);
    home.close().await
}

/// An admin is told that it failed, and it was stored all the same: that happens when the database goes away with the answer to a
/// `COMMIT`. The server looks at what is stored, and not at what it was told.
#[tokio::test]
async fn a_choice_of_which_nobody_knows_whether_it_is_stored_is_looked_at() -> Result<()> {
    let home = Home::new(Library::new().await?, &config()).await?;
    let db = &home.library.db;
    AssistantWorld::open(db, home.library.pages.team.id).await?;
    for sql in [
        "CREATE TABLE is_broken (is_it BOOLEAN)",
        "CREATE FUNCTION fail() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
           IF EXISTS (SELECT 1 FROM is_broken) THEN RAISE 'as the test wants it' USING ERRCODE = 'P0001'; END IF;
           RETURN NEW; END $$",
        "CREATE TRIGGER fail BEFORE INSERT ON instance_audit_log FOR EACH ROW EXECUTE FUNCTION fail()",
    ] {
        db.run(sql, &[]).await?;
    }
    let connection = format!("/api/admin/assistant/connections/{}", home.connection.id.0);
    for (method, at, body) in [
        (Method::PUT, ADMIN, json!({ "reader": "built_in" })),
        (Method::DELETE, connection.as_str(), Value::Null),
    ] {
        until("the model of the server has read everything", async || {
            Ok(home.models().await?.len() == 1 && home.meaning.is_settled())
        })
        .await?;
        let of_the_server = home.models().await?;
        let trial = home.try_model().await?;
        home.ask(Method::PUT, ADMIN, home.yes(&trial)).await?;
        home.until_ready().await?;
        until("only the new one is left", async || {
            let models = home.models().await?;
            Ok(models.len() == 1 && models != of_the_server)
        })
        .await?;
        db.run("DELETE FROM meaning_models", &[]).await?;
        db.run("INSERT INTO is_broken VALUES (TRUE)", &[]).await?;
        let failed = home.ask(method, at, body).await?;
        assert!(failed.status.is_server_error(), "{failed:?}");
        db.run("DELETE FROM is_broken", &[]).await?;
        until("the one of the server reads", async || {
            Ok(home.models().await? == of_the_server)
        })
        .await?;
    }
    home.close().await
}
