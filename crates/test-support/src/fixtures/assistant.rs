//! The assistant of a workspace.

use zettel_api::{AiConnectionId, AiConversationId, AiTurnId, PageId, SpaceId};

use super::{Actor, Fixture};
use crate::TestDb;

/// A workspace that uses a connection of its own, which asks for no key. Its owner has agreed.
#[derive(Debug, Clone, Copy)]
pub struct AssistantWorld {
    pub connection: AiConnectionId,
}

impl AssistantWorld {
    /// Where the connection goes. Nobody is there.
    pub const ORIGIN: &'static str = "http://127.0.0.1:9";
    /// The model that the workspace uses.
    pub const MODEL: &'static str = "made-up-large";

    /// Switches the assistant of a workspace on.
    ///
    /// # Errors
    ///
    /// Fails if a statement does.
    pub async fn create(db: &TestDb, workspace: &Fixture) -> anyhow::Result<Self> {
        let connection = AiConnectionId::generate();
        let (id, in_workspace) = (connection.0.to_string(), workspace.id.0.to_string());
        db.run(
            "WITH connection AS (
               INSERT INTO ai_connections (id, name, provider, address, origin, reach,
                                           person_daily_tokens, workspace_daily_tokens)
               VALUES ($1::uuid, 'At home', 'compatible', $2 || '/v1', $2, 'chosen', 300000, 3000000)
             ) INSERT INTO ai_models (connection_id, model, tools) VALUES ($1::uuid, $3, 'yes')",
            &[&id, Self::ORIGIN, Self::MODEL],
        )
        .await?;
        db.run(
            "WITH offered AS (
               INSERT INTO ai_connection_workspaces (workspace_id, connection_id)
               VALUES ($1::uuid, $2::uuid)
             ) INSERT INTO ai_workspaces (workspace_id, connection_id, model)
               VALUES ($1::uuid, $2::uuid, $3)",
            &[&in_workspace, &id, Self::MODEL],
        )
        .await?;
        let made = Self { connection };
        made.agree(db, workspace, &workspace.owner).await?;
        Ok(made)
    }

    /// A connection for every workspace that an admin of the server made, which nobody has chosen. `self_made` is
    /// from now on a workspace that somebody else made, and so not among them.
    ///
    /// # Errors
    ///
    /// Fails if a statement does.
    pub async fn for_what_admins_made(db: &TestDb, self_made: &Fixture) -> anyhow::Result<Self> {
        let connection = AiConnectionId::generate();
        db.run(
            "WITH connection AS (
               INSERT INTO ai_connections (id, name, provider, address, origin, reach,
                                           person_daily_tokens, workspace_daily_tokens)
               VALUES ($1::uuid, 'For the server', 'compatible', $2 || '/v1', $2, 'made_by_admins', 300000, 3000000)
             ) INSERT INTO ai_models (connection_id, model, tools) VALUES ($1::uuid, $3, 'yes')",
            &[&connection.0.to_string(), Self::ORIGIN, Self::MODEL],
        )
        .await?;
        let sql = "UPDATE workspaces SET made_by_admin = FALSE WHERE id = $1::uuid";
        db.run(sql, &[&self_made.id.0.to_string()]).await?;
        Ok(Self { connection })
    }

    /// Points every connection at `origin`, where a provider of a test is, speaking chat completions, with
    /// what everybody has agreed to. What was asked before went elsewhere.
    ///
    /// # Errors
    ///
    /// Fails if a statement does.
    pub async fn at(db: &TestDb, origin: &str) -> anyhow::Result<()> {
        let sql = "UPDATE ai_connections SET address = $1 || '/v1', origin = $1";
        db.run(sql, &[origin]).await?;
        db.run("UPDATE ai_agreements SET origin = $1", &[origin])
            .await?;
        Ok(())
    }

    /// One more model of the connection, which the workspace may choose instead.
    ///
    /// # Errors
    ///
    /// Fails if the statement does.
    pub async fn offer(&self, db: &TestDb, model: &str) -> anyhow::Result<()> {
        let sql =
            "INSERT INTO ai_models (connection_id, model, tools) VALUES ($1::uuid, $2, 'yes')";
        db.run(sql, &[&self.connection.0.to_string(), model])
            .await?;
        Ok(())
    }

    /// Opens a space to the assistant. Those of the fixtures are closed, as the column has it.
    ///
    /// # Errors
    ///
    /// Fails if the statement does.
    pub async fn open(db: &TestDb, space: SpaceId) -> anyhow::Result<()> {
        let sql = "UPDATE spaces SET assistant = 'open' WHERE id = $1::uuid";
        db.run(sql, &[&space.0.to_string()]).await?;
        Ok(())
    }

    /// A conversation of `member` with one question that was answered from `page`, and what that used of today.
    ///
    /// # Errors
    ///
    /// Fails if the statement does.
    pub async fn talk(
        db: &TestDb,
        workspace: &Fixture,
        member: &Actor,
        page: PageId,
    ) -> anyhow::Result<AiConversationId> {
        let (conversation, turn) = (AiConversationId::generate(), AiTurnId::generate());
        let ids = [
            workspace.id.0.to_string(),
            conversation.0.to_string(),
            member.id.0.to_string(),
            turn.0.to_string(),
            page.0.to_string(),
        ];
        let [workspace, conversation_id, member, turn, page] = &ids;
        db.run(
            "WITH talk AS (
               INSERT INTO ai_conversations (workspace_id, id, user_id, title)
               VALUES ($1::uuid, $2::uuid, $3::uuid, 'Rent')
             ), turn AS (
               INSERT INTO ai_turns (workspace_id, id, conversation_id, question, answer, state,
                                     connection_id, origin, agreed_at, model, ended_at)
               SELECT $1::uuid, $4::uuid, $2::uuid, 'When is the rent due?',
                      'On the **third** [[s1]].', 'done', w.connection_id, $6, now(), w.model, now()
                 FROM ai_workspaces w WHERE w.workspace_id = $1::uuid
             ), source AS (
               INSERT INTO ai_sources (workspace_id, turn_id, page_id, number)
               VALUES ($1::uuid, $4::uuid, $5::uuid, 1)
             ), lookups AS (
               INSERT INTO ai_lookups (workspace_id, turn_id, step, kind, words, page_id)
               VALUES ($1::uuid, $4::uuid, 1, 'search', 'rent due', NULL),
                      ($1::uuid, $4::uuid, 2, 'page', NULL, $5::uuid)
             )
             INSERT INTO ai_usage (workspace_id, user_id, connection_id, day, counted, input_tokens,
                                   output_tokens)
             SELECT $1::uuid, $3::uuid, w.connection_id, (now() AT TIME ZONE 'UTC')::date, 1500, 1200, 300
               FROM ai_workspaces w WHERE w.workspace_id = $1::uuid",
            &[workspace, conversation_id, member, turn, page, Self::ORIGIN],
        )
        .await?;
        Ok(conversation)
    }

    /// `member` agrees that their text goes there.
    ///
    /// # Errors
    ///
    /// Fails if the statement does.
    pub async fn agree(
        &self,
        db: &TestDb,
        workspace: &Fixture,
        member: &Actor,
    ) -> anyhow::Result<()> {
        let (workspace, member) = (workspace.id.0.to_string(), member.id.0.to_string());
        let sql = "INSERT INTO ai_agreements (workspace_id, user_id, origin) VALUES ($1::uuid, $2::uuid, $3)";
        db.run(sql, &[&workspace, &member, Self::ORIGIN]).await?;
        Ok(())
    }
}
