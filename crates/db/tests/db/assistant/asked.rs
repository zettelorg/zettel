//! What the tests of questions to the assistant begin with: a workspace with pages, an assistant that reads one
//! of its spaces, and a member who has agreed and has a conversation.

use anyhow::{Context as _, Result, bail};
use zettel_api::{AiConversationId, AiQuestion, AiTurnId, NewAiConversation, PageId, PartOf};
use zettel_db::assistant::{
    AnswerText, AskedTurn, Begins, Ended, GoOn, MaySend, NotBegun, RunningTurn, StoredTurn, Tokens,
    TurnEnd,
};
use zettel_db::{Db, DbError, Scope};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{AssistantWorld, PageWorld, World};

use crate::support::{scope, world};

pub(super) struct Asking {
    pub(super) test_db: TestDb,
    pub(super) world: World,
    pub(super) db: Db,
    pub(super) pages: PageWorld,
    pub(super) assistant: AssistantWorld,
    /// The member at a browser. They read the team's space because everybody does.
    pub(super) member: Scope,
    pub(super) owner: Scope,
    /// Of the member.
    pub(super) conversation: AiConversationId,
}

/// What a call to the provider may carry: the earlier answers, how many were left out, and the pages that the
/// running turn rests on which are gone, by id.
pub(super) type Sent = (Vec<String>, u32, Vec<PageId>);

pub(super) fn question(text: &str) -> Result<AiQuestion> {
    Ok(AiQuestion::try_from(text.to_owned())?)
}

/// A question that begins at a server which answers every other one that is running.
pub(crate) fn answered_here() -> Begins<'static> {
    Begins {
        id: AiTurnId::generate(),
        is_answered: &|_turn| true,
    }
}

pub(super) fn answer(text: &str) -> AnswerText {
    AnswerText::of(text)
}

impl Asking {
    pub(super) async fn begin() -> Result<Self> {
        let (test_db, world, db) = world().await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        let assistant = AssistantWorld::create(&test_db, &world.a).await?;
        AssistantWorld::open(&test_db, pages.team.id).await?;
        assistant.agree(&test_db, &world.a, &world.a.member).await?;
        let member = scope(&db, &world.a.member, world.a.id).await?;
        let owner = scope(&db, &world.a.owner, world.a.id).await?;
        let conversation = talk(&db, &member, "Rent").await?;
        Ok(Self {
            test_db,
            world,
            db,
            pages,
            assistant,
            member,
            owner,
            conversation,
        })
    }

    /// The member asks in their conversation, if they may.
    pub(super) async fn try_ask(
        &self,
        text: &str,
    ) -> Result<Result<RunningTurn, NotBegun>, DbError> {
        let question = question(text).map_err(DbError::Internal)?;
        let asked = AskedTurn {
            conversation: self.conversation,
            question: &question,
            instead_of: None,
        };
        self.db
            .begin_ai_turn(&self.member, asked, answered_here())
            .await
    }

    pub(super) async fn ask(&self, text: &str) -> Result<RunningTurn> {
        match self.try_ask(text).await? {
            Ok(turn) => Ok(turn),
            Err(why) => bail!("not begun: {why:?}"),
        }
    }

    /// A question of the member that was answered with `text`, after the model was given something of
    /// `reads`. Like every answer it was written with the earlier ones before it that might go along.
    pub(super) async fn answered(&self, text: &str, reads: &[PageId]) -> Result<AiTurnId> {
        let mut turn = self.ask("And then?").await?;
        self.may_send(&turn).await?;
        for page in reads {
            turn.give(*page).context("too many pages")?;
        }
        self.may_send(&turn).await?;
        let id = turn.id();
        self.end(turn, TurnEnd::Done, text).await?;
        Ok(id)
    }

    pub(super) async fn end(&self, turn: RunningTurn, end: TurnEnd, text: &str) -> Result<()> {
        let none = Tokens::default();
        let ended = self.db.end_ai_turn(&turn, end, &answer(text), none).await?;
        anyhow::ensure!(ended == Ended::Stored, "{ended:?}");
        Ok(())
    }

    /// Asks before a call to the provider that sends about `tokens`. Fails if the turn may not go on.
    pub(super) async fn go_ahead(&self, turn: &RunningTurn, tokens: u32) -> Result<MaySend> {
        match self.db.go_on_with_ai_turn(turn, |_| tokens).await? {
            GoOn::Send(may) => Ok(*may),
            other @ (GoOn::End(_) | GoOn::NotThere) => bail!("it may not go on: {other:?}"),
        }
    }

    /// Asks before a call to the provider, and gives back what the call would have taken of the day.
    pub(super) async fn may_send(&self, turn: &RunningTurn) -> Result<Sent> {
        let may = self.go_ahead(turn, 100).await?;
        let answers = may.earlier().iter().map(|it| it.answer.as_str().to_owned());
        let mut gone = may.gone().to_vec();
        gone.sort_by_key(|page| page.0);
        let sent = (answers.collect(), may.left_out(), gone);
        self.db.settle_ai_usage(may, Tokens::default()).await?;
        Ok(sent)
    }

    /// The member has used something of today, which a call for `turn` took.
    pub(super) async fn has_used_something(&self, turn: &RunningTurn) -> Result<()> {
        let call = self.go_ahead(turn, 1_000).await?;
        let used = Tokens {
            input: 900,
            cached: 0,
            output: 100,
        };
        Ok(self.db.settle_ai_usage(call, used).await?)
    }

    /// How the turn ends when it asks before a call. Fails if it may go on.
    pub(super) async fn ends(&self, turn: &RunningTurn) -> Result<Option<TurnEnd>> {
        match self.db.go_on_with_ai_turn(turn, |_| 100).await? {
            GoOn::End(end) => Ok(Some(end)),
            GoOn::NotThere => Ok(None),
            GoOn::Send(may) => bail!("it may go on: {may:?}"),
        }
    }

    /// The questions of the member's conversation, in the order in which they were asked. The list that they get has the last
    /// one first: see `a_part_of_a_conversation_weighs_no_more_than_it_may`.
    pub(super) async fn turns(&self) -> Result<Vec<StoredTurn>> {
        let stored = self
            .db
            .ai_conversation(&self.member, self.conversation, PartOf::default());
        let mut turns = stored.await?.turns;
        turns.reverse();
        Ok(turns)
    }

    /// How many rows the tables of conversations have in the workspace of the member.
    pub(super) async fn kept(&self) -> Result<Vec<Option<String>>> {
        let sql = "SELECT concat_ws(' ',
                     (SELECT count(*) FROM ai_conversations WHERE workspace_id = $1::uuid),
                     (SELECT count(*) FROM ai_turns WHERE workspace_id = $1::uuid),
                     (SELECT count(*) FROM ai_sources WHERE workspace_id = $1::uuid),
                     (SELECT count(*) FROM ai_lookups WHERE workspace_id = $1::uuid),
                     (SELECT count(*) FROM ai_usage WHERE workspace_id = $1::uuid))";
        let workspace = self.world.a.id.0.to_string();
        self.test_db.texts(sql, &[&workspace]).await
    }
}

/// Begins a conversation of whoever `scope` is.
pub(super) async fn talk(db: &Db, scope: &Scope, title: &str) -> Result<AiConversationId> {
    let new = NewAiConversation {
        title: title.to_owned().try_into()?,
    };
    Ok(db.create_ai_conversation(scope, &new).await?.id)
}
