//! What the admins of a workspace and its members do.

use anyhow::Result;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_ai_mock::{MODEL, MockModels};
use zettel_api::{
    AiAgreement, AiOff, AiSettings, AiStanding, ApiErrorCode, SpaceAssistant, WorkspaceId,
};
use zettel_test_support::fixtures::{Actor, PageWorld};

use super::{Rig, input, with};

fn assistant(workspace: WorkspaceId, rest: &str) -> String {
    format!("/api/workspaces/{}/assistant{rest}", workspace.0)
}

impl Rig {
    async fn standing(&self, actor: &Actor) -> Result<AiStanding> {
        let uri = assistant(self.world.a.id, "");
        self.send(actor, Method::GET, &uri, Value::Null)
            .await?
            .json()
    }
}

#[tokio::test]
async fn a_workspace_has_it_when_its_admins_say_so_and_each_member_is_asked() -> Result<()> {
    let (rig, provider) = (Rig::new().await?, MockModels::start_without_a_key().await?);
    let (a, b) = (&rig.world.a, &rig.world.b);
    let none = json!({ "change": "none" });
    let new = with(input(&provider, none), "models", json!([MODEL]));
    let only = json!({ "to": "chosen", "workspace_ids": [a.id] });
    let connection = rig.add(with(new, "reach", only)).await?;
    // There is one to choose, and nobody has.
    let off = AiStanding::Off {
        why: AiOff::NotChosen,
    };
    assert_eq!(rig.standing(&a.member).await?, off);

    let settings = assistant(a.id, "/settings");
    let seen = rig.send(&a.admin, Method::GET, &settings, Value::Null);
    let seen: AiSettings = seen.await?.json()?;
    assert_eq!(seen.choice, None);
    assert_eq!(seen.offers.len(), 1);
    // The address is for the admins of the server. The others learn where it goes, and no more.
    let address = connection.address.as_str();
    assert!(!serde_json::to_string(&seen)?.contains(address));
    let elsewhere = assistant(b.id, "/settings");
    let elsewhere = rig.send(&b.admin, Method::GET, &elsewhere, Value::Null);
    assert!(elsewhere.await?.json::<AiSettings>()?.offers.is_empty());

    let choice = json!({ "choice": { "connection_id": connection.id, "model": MODEL } });
    let foreign = assistant(b.id, "/settings");
    let refused = rig.send(&b.admin, Method::PUT, &foreign, choice.clone());
    assert_eq!(refused.await?.refused_as()?, (404, ApiErrorCode::NotFound));
    let on = rig.send(&a.admin, Method::PUT, &settings, choice).await?;
    assert_eq!(on.status, StatusCode::NO_CONTENT);

    let AiStanding::On {
        model,
        destination,
        agreement,
    } = rig.standing(&a.member).await?
    else {
        anyhow::bail!("off");
    };
    assert_eq!(model.as_str(), MODEL);
    assert_eq!(agreement, AiAgreement::Missing);
    let agreement = assistant(a.id, "/agreement");
    let other = json!({ "origin": "https://api.example.org" });
    let refused = rig.send(&a.member, Method::PUT, &agreement, other).await?;
    assert_eq!(refused.refused_as()?, (409, ApiErrorCode::Conflict));
    let shown = json!({ "origin": destination.origin });
    let agreed = rig.send(&a.member, Method::PUT, &agreement, shown).await?;
    assert_eq!(agreed.status, StatusCode::NO_CONTENT);
    let has_agreed = |standing| {
        let given = |agreement| matches!(agreement, AiAgreement::Given { .. });
        matches!(standing, AiStanding::On { agreement, .. } if given(agreement))
    };
    assert!(has_agreed(rig.standing(&a.member).await?));
    assert!(!has_agreed(rig.standing(&a.admin).await?));
    let withdrawn = rig.send(&a.member, Method::DELETE, &agreement, Value::Null);
    assert_eq!(withdrawn.await?.status, StatusCode::NO_CONTENT);
    assert!(!has_agreed(rig.standing(&a.member).await?));

    // A missing field must not switch it off.
    let nothing = rig
        .send(&a.admin, Method::PUT, &settings, json!({}))
        .await?;
    assert_eq!(nothing.refused_as()?, (400, ApiErrorCode::BadRequest));
    assert_ne!(rig.standing(&a.member).await?, off);
    let switched = json!({ "choice": null });
    rig.send(&a.admin, Method::PUT, &settings, switched).await?;
    assert_eq!(rig.standing(&a.member).await?, off);
    // None of all this has sent anything.
    assert!(provider.got().is_empty());
    rig.db.close().await
}

/// An admin of the workspace learns neither that a private space exists nor whether it is open.
#[tokio::test]
async fn what_somebody_does_with_their_private_space_is_in_no_log() -> Result<()> {
    let rig = Rig::new().await?;
    let a = &rig.world.a;
    let pages = PageWorld::create(&rig.db, a).await?;
    let uri = |space: zettel_api::SpaceId| {
        let (workspace, space) = (a.id.0, space.0);
        format!("/api/workspaces/{workspace}/spaces/{space}/assistant")
    };
    let open = json!({ "assistant": SpaceAssistant::Open });
    let private = uri(pages.private.id);
    let hidden = rig.send(&a.admin, Method::PUT, &private, open.clone());
    let unknown = uri(zettel_api::SpaceId::generate());
    let unknown = rig.send(&a.admin, Method::PUT, &unknown, open.clone());
    assert_eq!(hidden.await?.body, unknown.await?.body);
    let log = format!("/api/workspaces/{}/audit", a.id.0);
    let log = async || rig.send(&a.admin, Method::GET, &log, Value::Null).await;
    let before = log().await?.body;
    let opened = rig.send(&a.member, Method::PUT, &private, open).await?;
    assert_eq!(
        opened.json::<zettel_api::Space>()?.assistant,
        SpaceAssistant::Open
    );
    assert_eq!(log().await?.body, before);
    rig.db.close().await
}
