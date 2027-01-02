//! Search by meaning with a model that an admin of the server has chosen: from the trial to what people find.

use std::sync::Arc;

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_ai_mock::{KEY, MEANING, Misbehaviour, MockModels};
use zettel_api::{
    AiConnection, AiPlace, MeaningInfo, MeaningOverview, MeaningReading, MeaningState,
    MeaningTrial, MeaningUnfit, PageId, SearchHit, SearchResponse,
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

    async fn overview(&self) -> Result<MeaningOverview> {
        self.ask(Method::GET, ADMIN, Value::Null).await?.json()
    }

    async fn try_model(&self) -> Result<MeaningTrial> {
        let input = json!({ "connection_id": self.connection.id, "model": MEANING });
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

    fn tried(&self) -> Value {
        json!({ "reader": "tried", "connection_id": self.connection.id, "model": MEANING })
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
    assert!(nowhere.is_on && nowhere.destination.is_none());

    // Nobody chooses what was not tried.
    let refused = home.ask(Method::PUT, ADMIN, home.tried()).await?;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    let MeaningTrial::Fit {
        model,
        found,
        built_in_found,
        prefixes_unknown,
        minutes,
    } = home.try_model().await?
    else {
        anyhow::bail!("it is of no use: {:?}", home.overview().await?);
    };
    assert!(
        found.right >= 10 && found.wrong < found.unanswered / 2,
        "{found:?}"
    );
    assert!(built_in_found.right > 0 && prefixes_unknown && minutes >= 1);
    assert_eq!(model.destination.place, AiPlace::OwnNetwork);

    let chosen = home.ask(Method::PUT, ADMIN, home.tried()).await?;
    let chosen: MeaningOverview = chosen.json()?;
    assert_eq!(chosen.model.as_ref(), Some(&model));
    until("it has read everything", async || {
        Ok(home.overview().await?.reading == MeaningReading::Ready)
    })
    .await?;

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
    let info = home.info(guest).await?;
    assert_eq!(info.destination, Some(model.destination));
    assert_eq!(
        info.model.map(|it| it.as_str().to_owned()),
        Some(MEANING.to_owned())
    );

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
    assert!(home.info(guest).await?.destination.is_none());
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
    let refused = home.ask(Method::PUT, ADMIN, home.tried()).await?;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert!(home.overview().await?.model.is_none());
    home.close().await
}
