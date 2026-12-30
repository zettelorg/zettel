//! A request asks who sent it and what they are in its workspace at once. Whoever is let in by that is whoever is let in
//! by asking one after the other.

use anyhow::{Context as _, Result};
use zettel_api::{ApiErrorCode, ApiTokenSecret, TokenScope, WorkspaceId};
use zettel_db::{Arrival, Channel, ClientInfo, Db, DbError, Principal, Scope, SecretHash};
use zettel_test_support::fixtures::{Actor, AssistantWorld, PageWorld};

use crate::support::{refused_as, run, session_hash, world};

/// What somebody shows with a request.
enum Shown<'a> {
    Session(&'a Actor),
    /// An API token, by its secret.
    Token(&'a str),
    /// The session of their person.
    Assistant(&'a Actor),
}

impl Shown<'_> {
    async fn arrives(&self, db: &Db, asked: Option<WorkspaceId>) -> Result<Option<Arrival>> {
        Ok(match self {
            Self::Session(actor) => {
                let client = ClientInfo::default();
                db.session_arrives(&session_hash(actor)?, client, asked)
                    .await?
            }
            Self::Token(secret) => {
                let secret = ApiTokenSecret::try_from((*secret).to_owned())?;
                db.token_arrives(&SecretHash::of(&secret), Channel::Rest, asked)
                    .await?
            }
            Self::Assistant(actor) => db.assistant_arrives(&session_hash(actor)?, asked).await?,
        })
    }

    async fn is(&self, db: &Db) -> Result<Option<Principal>> {
        Ok(match self {
            Self::Session(actor) => {
                let client = ClientInfo::default();
                let found = db
                    .principal_by_session(&session_hash(actor)?, client)
                    .await?;
                found.map(Principal::from)
            }
            Self::Token(secret) => {
                let secret = ApiTokenSecret::try_from((*secret).to_owned())?;
                db.principal_by_token(&SecretHash::of(&secret), Channel::Rest)
                    .await?
            }
            Self::Assistant(actor) => db.assistant_by_session(&session_hash(actor)?).await?,
        })
    }
}

/// All that a scope says of whoever it is, or why there is none.
fn told(entered: Result<Scope, DbError>) -> Result<String> {
    match entered {
        Ok(scope) => Ok(format!("{scope:?}")),
        Err(DbError::Refused(refusal)) => Ok(format!("{refusal:?}")),
        Err(error) => Err(error.into()),
    }
}

#[tokio::test]
async fn whoever_arrives_is_let_in_like_whoever_enters() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let (a, b) = (&world.a, &world.b);
    let pages = PageWorld::create(&test_db, a).await?;
    AssistantWorld::create(&test_db, a).await?;
    let mut tokens = Vec::new();
    for actor in [&a.owner, &a.guest, &world.both] {
        for scope in [TokenScope::Read, TokenScope::Admin] {
            tokens.push(a.api_token(&test_db, actor, scope).await?);
        }
        let space = a.space_token(&test_db, actor, TokenScope::Write, pages.team.id);
        tokens.push(space.await?);
    }
    let people = [
        &a.owner,
        &a.admin,
        &a.member,
        &a.guest,
        &b.owner,
        &world.both,
        &world.outsider,
        &world.instance_admin,
    ];
    let shown = people
        .iter()
        .flat_map(|actor| [Shown::Session(actor), Shown::Assistant(actor)]);
    let shown: Vec<_> = shown
        .chain(tokens.iter().map(|secret| Shown::Token(secret)))
        .collect();
    let mut inside = 0;
    for shown in &shown {
        let caller = shown.is(&db).await?.context("they are somebody")?;
        for workspace in [a.id, b.id, WorkspaceId::generate()] {
            let arrival = shown
                .arrives(&db, Some(workspace))
                .await?
                .context("the same")?;
            assert_eq!(format!("{:?}", arrival.caller()), format!("{caller:?}"));
            let let_in = db.let_in(arrival).await;
            let let_in = let_in.map(|(who, scope)| {
                assert_eq!(format!("{who:?}"), format!("{caller:?}"));
                scope
            });
            inside += usize::from(let_in.is_ok());
            let entered = db.enter(&caller, workspace).await;
            assert_eq!(told(let_in)?, told(entered)?);
        }
        // Whoever asks for no workspace gets into none.
        let nowhere = shown.arrives(&db, None).await?.context("the same")?;
        let refused = refused_as(db.let_in(nowhere).await);
        assert_eq!(refused, Some(ApiErrorCode::NotFound));
    }
    assert!(inside > 14, "{inside} prove little");
    test_db.close().await
}

/// Nothing is kept from one request to the next: what has ended is over for the one after it.
#[tokio::test]
async fn whatever_has_ended_is_over_for_the_next_request() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let (a, pool) = (&world.a, test_db.pool());
    let secret = a.api_token(&test_db, &a.member, TokenScope::Full).await?;
    let asked = Some(a.id);
    let (member, program) = (Shown::Session(&a.member), Shown::Token(&secret));
    for shown in [&member, &program] {
        let arrival = shown
            .arrives(&db, asked)
            .await?
            .context("they are somebody")?;
        db.let_in(arrival).await?;
    }
    // Somebody who is no member any more is still somebody, and their token is gone with their place.
    let leave = "DELETE FROM memberships WHERE user_id = $1";
    run(pool, leave, &a.member).await?;
    let arrival = member
        .arrives(&db, asked)
        .await?
        .context("still signed in")?;
    let refused = refused_as(db.let_in(arrival).await);
    assert_eq!(refused, Some(ApiErrorCode::NotFound));
    assert!(program.arrives(&db, asked).await?.is_none());

    let secret = a.api_token(&test_db, &a.owner, TokenScope::Full).await?;
    let (owner, program) = (Shown::Session(&a.owner), Shown::Token(&secret));
    run(pool, "DELETE FROM api_tokens WHERE user_id = $1", &a.owner).await?;
    assert!(program.arrives(&db, asked).await?.is_none());
    run(
        pool,
        "UPDATE sessions SET expires_at = now() WHERE user_id = $1",
        &a.owner,
    )
    .await?;
    assert!(owner.arrives(&db, asked).await?.is_none());
    run(
        pool,
        "UPDATE users SET disabled_at = now() WHERE id = $1",
        &a.admin,
    )
    .await?;
    assert!(
        Shown::Session(&a.admin)
            .arrives(&db, asked)
            .await?
            .is_none()
    );
    assert!(
        Shown::Assistant(&a.admin)
            .arrives(&db, asked)
            .await?
            .is_none()
    );
    test_db.close().await
}
