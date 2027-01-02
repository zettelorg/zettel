//! The conversations of a member with the assistant: whose they are, how many, and when they go.

use anyhow::{Context as _, Result};
use zettel_api::{
    AiConversationId, AiConversationTitle, ApiErrorCode, ChangeKey, Made, NewAiConversation,
    PartOf, TokenScope, WorkspaceRole,
};
use zettel_db::assistant::{MOST_CONVERSATIONS, TurnEnd};
use zettel_db::{Db, DoneAlready, NamedChange, Refusal, Scope};

use super::asked::{Asking, answered_here, talk};
use crate::support::{principal, refusal, refused_as, scope, session_hash, token_scope};

fn title(text: &str) -> Result<AiConversationTitle> {
    Ok(text.to_owned().try_into()?)
}

/// What `scope` is told about `conversation` on each way to it: reading, renaming, deleting, asking in it.
async fn told(db: &Db, scope: &Scope, conversation: AiConversationId) -> Result<Vec<Refusal>> {
    let question = super::asked::question("What is in it?")?;
    let asked = zettel_db::assistant::AskedTurn {
        conversation,
        question: &question,
        instead_of: None,
    };
    Ok(vec![
        refusal(
            db.ai_conversation(scope, conversation, PartOf::default())
                .await,
        )?,
        refusal(
            db.rename_ai_conversation(scope, conversation, &title("Mine")?)
                .await,
        )?,
        refusal(db.begin_ai_turn(scope, asked, answered_here()).await)?,
        refusal(db.delete_ai_conversation(scope, conversation).await)?,
    ])
}

#[tokio::test]
async fn a_conversation_is_there_for_its_person_and_for_nobody_else() -> Result<()> {
    let t = Asking::begin().await?;
    let (db, a) = (&t.db, &t.world.a);
    t.answered("On the third [[s1]].", &[t.pages.root]).await?;
    let asked = t.ask("And the deposit?").await?;
    t.has_used_something(&asked).await?;
    t.end(asked, TurnEnd::Stopped, "").await?;
    let before = t.kept().await?;

    // Whatever their role, and also who is a member of this workspace and of another.
    let both = scope(db, &t.world.both, a.id).await?;
    let admin = scope(db, &a.admin, a.id).await?;
    for (who, other) in [("owner", &t.owner), ("admin", &admin), ("both", &both)] {
        let unknown = told(db, other, t.conversation).await?;
        assert_eq!(unknown, [Refusal::NO_CONVERSATION; 4], "{who}");
        assert!(db.ai_conversations(other).await?.is_empty(), "{who}");
    }
    // Somebody else's is told as one that nobody has.
    let nobody_has = told(db, &t.owner, AiConversationId::generate()).await?;
    assert_eq!(nobody_has, [Refusal::NO_CONVERSATION; 4]);
    // The same person in another workspace does not have it there.
    let elsewhere = scope(db, &t.world.both, t.world.b.id).await?;
    let of_both = talk(db, &both, "Mine").await?;
    let wrong_place = db
        .ai_conversation(&elsewhere, of_both, PartOf::default())
        .await;
    assert_eq!(refusal(wrong_place)?, Refusal::NO_CONVERSATION);
    db.delete_ai_conversation(&both, of_both).await?;

    // Not a program with a token of its person, however much the token may do.
    let program = token_scope(&t.test_db, db, a, &a.member, TokenScope::Admin).await?;
    assert_eq!(
        told(db, &program, t.conversation).await?,
        [Refusal::TAKES_A_PERSON; 4]
    );
    let listed = db.ai_conversations(&program).await;
    assert_eq!(refusal(listed)?, Refusal::TAKES_A_PERSON);
    // Nor the assistant itself, which reads pages for its person.
    let found = db.assistant_by_session(&session_hash(&a.member)?).await?;
    let assistant = db.enter(&found.context("not signed in")?, a.id).await?;
    assert_eq!(
        told(db, &assistant, t.conversation).await?,
        [Refusal::ASSISTANT_ONLY_READS; 4]
    );
    // A guest has no assistant.
    let guest = scope(db, &a.guest, a.id).await?;
    let made = db.ai_conversations(&guest).await;
    assert_eq!(refused_as(made), Some(ApiErrorCode::Forbidden));
    assert_eq!(t.kept().await?, before, "somebody changed something");

    let own = db.ai_conversations(&t.member).await?;
    assert_eq!(own.len(), 1);
    let more = title("Rent and more")?;
    let renamed = db.rename_ai_conversation(&t.member, t.conversation, &more);
    assert_eq!(renamed.await?.title, more);
    db.delete_ai_conversation(&t.member, t.conversation).await?;
    // What it used of the day is not taken back.
    assert_eq!(t.kept().await?, [Some("0 0 0 0 1".to_owned())]);
    let again = db.delete_ai_conversation(&t.member, t.conversation).await;
    assert_eq!(refusal(again)?, Refusal::NO_CONVERSATION);
    t.test_db.close().await
}

#[tokio::test]
async fn a_member_keeps_no_more_conversations_than_one_answer_lists() -> Result<()> {
    let t = Asking::begin().await?;
    let filled = t
        .test_db
        .run(
            "INSERT INTO ai_conversations (workspace_id, id, user_id, title, used_at)
             SELECT $1::uuid, gen_random_uuid(), $2::uuid, 'Number ' || n, now() - n * interval '1 minute'
               FROM generate_series(1, $3::int) n",
            &[
                &t.world.a.id.0.to_string(),
                &t.world.a.member.id.0.to_string(),
                &(MOST_CONVERSATIONS - 2).to_string(),
            ],
        )
        .await?;
    assert_eq!(i64::try_from(filled)?, MOST_CONVERSATIONS - 2);
    let last = talk(&t.db, &t.member, "The last one").await?;
    let one_more = NewAiConversation {
        title: title("One too many")?,
    };
    let refused = t.db.create_ai_conversation(&t.member, &one_more).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Conflict));
    // Somebody else has room of their own.
    talk(&t.db, &t.owner, "Mine").await?;

    let listed = t.db.ai_conversations(&t.member).await?;
    assert_eq!(i64::try_from(listed.len())?, MOST_CONVERSATIONS);
    // The one that was used last comes first.
    assert_eq!(listed[0].id, last);
    assert_eq!(listed[1].id, t.conversation);
    assert_eq!(listed[2].title.as_str(), "Number 1");
    t.db.delete_ai_conversation(&t.member, last).await?;
    talk(&t.db, &t.member, "There is room again").await?;
    t.test_db.close().await
}

/// What somebody asked is theirs as a member. It is not kept for a workspace that they are no part of.
#[tokio::test]
async fn conversations_go_with_the_membership_and_stay_while_somebody_is_a_guest() -> Result<()> {
    let t = Asking::begin().await?;
    let (db, a) = (&t.db, &t.world.a);
    t.answered("On the third [[s1]].", &[t.pages.root]).await?;
    let asked = t.ask("And the deposit?").await?;
    t.has_used_something(&asked).await?;
    let of_owner = talk(db, &t.owner, "Mine").await?;
    let member = a.member.id;

    db.change_role(&t.owner, member, WorkspaceRole::Guest)
        .await?;
    let as_guest = scope(db, &a.member, a.id).await?;
    let hidden = db
        .ai_conversation(&as_guest, t.conversation, PartOf::default())
        .await;
    assert_eq!(refused_as(hidden), Some(ApiErrorCode::Forbidden));
    db.change_role(&t.owner, member, WorkspaceRole::Member)
        .await?;
    let back = scope(db, &a.member, a.id).await?;
    let kept = db
        .ai_conversation(&back, t.conversation, PartOf::default())
        .await?;
    assert_eq!(kept.turns.len(), 2);

    assert_eq!(t.kept().await?, [Some("2 2 2 0 1".to_owned())]);
    db.remove_member(&t.owner, member).await?;
    // How much they used of the day stays: see `limits.rs`.
    assert_eq!(t.kept().await?, [Some("1 0 0 0 1".to_owned())]);
    assert_eq!(db.ai_conversations(&t.owner).await?[0].id, of_owner);
    // Their session is good, and they are a stranger here now.
    let gone = db.enter(&principal(db, &a.member).await?, a.id).await;
    assert_eq!(refusal(gone)?, Refusal::NO_WORKSPACE);
    t.test_db.close().await
}

/// A request is let in with the role that its person had a moment before. What counts is the role that they
/// have once the request has the lock of the workspace.
#[tokio::test]
async fn whoever_is_made_a_guest_while_their_request_waits_changes_no_conversation() -> Result<()> {
    let t = Asking::begin().await?;
    let (db, a) = (&t.db, &t.world.a);
    db.change_role(&t.owner, a.member.id, WorkspaceRole::Guest)
        .await?;
    let before = t.kept().await?;
    let forbidden = Some(ApiErrorCode::Forbidden);
    let new = NewAiConversation {
        title: title("One more")?,
    };
    let made = db.create_ai_conversation(&t.member, &new).await;
    assert_eq!(refused_as(made), forbidden);
    let mine = title("Mine")?;
    let renamed = db.rename_ai_conversation(&t.member, t.conversation, &mine);
    assert_eq!(refused_as(renamed.await), forbidden);
    let deleted = db.delete_ai_conversation(&t.member, t.conversation).await;
    assert_eq!(refused_as(deleted), forbidden);
    assert_eq!(t.kept().await?, before);
    let titles = "SELECT title FROM ai_conversations";
    assert_eq!(
        t.test_db.texts(titles, &[]).await?,
        [Some("Rent".to_owned())]
    );
    t.test_db.close().await
}

/// Whoever sends a change once more is told what it made, by the rule of the list that shows such a thing. A
/// guest reads no conversation, and so is told of none, also not of one that they made as a member.
#[tokio::test]
async fn a_conversation_that_a_change_made_is_named_to_its_person_while_they_read_it() -> Result<()>
{
    let t = Asking::begin().await?;
    let (db, a) = (&t.db, &t.world.a);
    let body = b"a conversation";
    let named = NamedChange::new(ChangeKey::generate(), "POST", "/api/somewhere", body);
    let caller = principal(db, &a.member).await?.naming(Some(named));
    let asking = db.enter(&caller, a.id).await?;
    let new = NewAiConversation {
        title: title("Deposit")?,
    };
    let conversation_id = db.create_ai_conversation(&asking, &new).await?.id;
    let again = db.create_ai_conversation(&asking, &new).await;
    assert_eq!(refused_as(again), Some(ApiErrorCode::AlreadyDone));
    let made = |made| Some(DoneAlready { made });
    let theirs = Made::AiConversation { conversation_id };
    assert_eq!(db.done_already(&caller).await?, made(Some(theirs)));

    db.change_role(&t.owner, a.member.id, WorkspaceRole::Guest)
        .await?;
    assert_eq!(db.done_already(&caller).await?, made(None));
    db.change_role(&t.owner, a.member.id, WorkspaceRole::Member)
        .await?;
    assert_eq!(db.done_already(&caller).await?, made(Some(theirs)));
    t.test_db.close().await
}
