//! Two workspaces with the same shape, so a test can try to reach from one into the other.

use sqlx::PgPool;
use zettel_api::{
    ApiTokenId, ApiTokenSecret, GroupId, InstanceRole, InviteId, InviteToken, ResetToken, SpaceId,
    TokenScope, WorkspaceId, WorkspaceRole,
};

use super::people::{Actor, random_bytes, stored_hash};
use crate::TestDb;

/// A claimed server with two workspaces.
#[derive(Debug, Clone)]
pub struct World {
    /// Admin of the server, and in no workspace.
    pub instance_admin: Actor,
    /// In no workspace. They came through a sign-in provider by themselves.
    pub outsider: Actor,
    /// An owner of both workspaces.
    pub both: Actor,
    pub a: Fixture,
    pub b: Fixture,
    /// The secret of a reset link for `outsider`.
    pub reset_token: String,
}

/// A workspace with one person per role (and [`World::both`] as a second owner), a group that
/// holds its member, a pending invite and an API token.
#[derive(Debug, Clone)]
pub struct Fixture {
    pub id: WorkspaceId,
    pub slug: String,
    pub owner: Actor,
    pub admin: Actor,
    pub member: Actor,
    pub guest: Actor,
    pub group: GroupId,
    /// For a member, made by `admin`.
    pub invite: InviteId,
    /// The secret of `invite`, as it goes in the link.
    pub invite_token: String,
    /// Belongs to `member`, and can only read.
    pub token: ApiTokenId,
}

impl World {
    /// Fills an empty database.
    ///
    /// # Errors
    ///
    /// Fails if a statement does.
    pub async fn create(db: &TestDb) -> anyhow::Result<Self> {
        let pool = db.pool();
        sqlx::query("UPDATE instance_settings SET claimed_at = now()")
            .execute(pool)
            .await?;
        let both = Actor::create(pool, "Both", InstanceRole::User).await?;
        let outsider = Actor::create(pool, "Outsider", InstanceRole::User).await?;
        let world = Self {
            instance_admin: Actor::create(pool, "Root", InstanceRole::Admin).await?,
            reset_token: reset_link(pool, &outsider).await?,
            outsider,
            a: Fixture::create(pool, "a", &both).await?,
            b: Fixture::create(pool, "b", &both).await?,
            both,
        };
        if keeps_let_in(pool).await? {
            sqlx::query("UPDATE workspaces SET made_by_admin = TRUE")
                .execute(pool)
                .await?;
            sqlx::query("UPDATE users SET let_in = 'by_provider' WHERE id = $1")
                .bind(world.outsider.id.0)
                .execute(pool)
                .await?;
        }
        Ok(world)
    }
}

impl Fixture {
    async fn create(pool: &PgPool, slug: &str, second_owner: &Actor) -> anyhow::Result<Self> {
        let id = WorkspaceId::generate();
        sqlx::query("INSERT INTO workspaces (id, name, slug) VALUES ($1, $2, $3)")
            .bind(id.0)
            .bind(format!("Workspace {slug}"))
            .bind(slug)
            .execute(pool)
            .await?;
        join(pool, id, second_owner, WorkspaceRole::Owner).await?;
        let admin = newcomer(pool, id, slug, WorkspaceRole::Admin).await?;
        let member = newcomer(pool, id, slug, WorkspaceRole::Member).await?;
        let (invite, invite_token) = invite(pool, id, &admin).await?;
        Ok(Self {
            id,
            slug: slug.to_owned(),
            owner: newcomer(pool, id, slug, WorkspaceRole::Owner).await?,
            guest: newcomer(pool, id, slug, WorkspaceRole::Guest).await?,
            group: group(pool, id, "Friends", &[&member]).await?,
            invite,
            invite_token,
            token: token(pool, id, &member, TokenScope::Read).await?.0,
            admin,
            member,
        })
    }

    /// Makes an API token for `actor`, who must be a member, and returns its secret.
    ///
    /// # Errors
    ///
    /// Fails if the token cannot be stored.
    pub async fn api_token(
        &self,
        db: &TestDb,
        actor: &Actor,
        scope: TokenScope,
    ) -> anyhow::Result<String> {
        Ok(token(db.pool(), self.id, actor, scope).await?.1)
    }

    /// The same for a token that may only go into `space`.
    ///
    /// # Errors
    ///
    /// Fails if the token cannot be stored, for example because its scope does not fit a space.
    pub async fn space_token(
        &self,
        db: &TestDb,
        actor: &Actor,
        scope: TokenScope,
        space: SpaceId,
    ) -> anyhow::Result<String> {
        let (id, secret) = token(db.pool(), self.id, actor, scope).await?;
        sqlx::query(
            "UPDATE api_tokens SET space_id = $2, mcp_writes_everywhere = FALSE WHERE id = $1",
        )
        .bind(id.0)
        .bind(space.0)
        .execute(db.pool())
        .await?;
        Ok(secret)
    }

    /// Creates an account called `name`, signs it in and makes it a member.
    ///
    /// # Errors
    ///
    /// Fails if the account cannot be stored, for example because `name` is in use.
    pub async fn person(
        &self,
        db: &TestDb,
        name: &str,
        role: WorkspaceRole,
    ) -> anyhow::Result<Actor> {
        let actor = Actor::create(db.pool(), name, InstanceRole::User).await?;
        join(db.pool(), self.id, &actor, role).await?;
        Ok(actor)
    }

    /// Makes a group with these members of the workspace in it.
    ///
    /// # Errors
    ///
    /// Fails if there is a group called `name`, or somebody is not a member.
    pub async fn group_of(
        &self,
        db: &TestDb,
        name: &str,
        members: &[&Actor],
    ) -> anyhow::Result<GroupId> {
        group(db.pool(), self.id, name, members).await
    }
}

async fn reset_link(pool: &PgPool, actor: &Actor) -> anyhow::Result<String> {
    let secret = ResetToken::from_bytes(&random_bytes(actor.id.0));
    sqlx::query(
        "INSERT INTO password_resets (token_sha256, user_id, expires_at)
         VALUES ($1, $2, now() + interval '1 day')",
    )
    .bind(stored_hash(secret.expose()))
    .bind(actor.id.0)
    .execute(pool)
    .await?;
    Ok(secret.into())
}

async fn join(
    pool: &PgPool,
    workspace: WorkspaceId,
    actor: &Actor,
    role: WorkspaceRole,
) -> anyhow::Result<()> {
    sqlx::query("INSERT INTO memberships (workspace_id, user_id, role) VALUES ($1, $2, $3)")
        .bind(workspace.0)
        .bind(actor.id.0)
        .bind(role.as_str())
        .execute(pool)
        .await?;
    keep_let_in(pool, actor, role).await
}

/// As if an admin of the server had made the workspace. A database that is left at an older migration has no place
/// for it.
async fn keep_let_in(pool: &PgPool, actor: &Actor, role: WorkspaceRole) -> anyhow::Result<()> {
    if role == WorkspaceRole::Guest || !keeps_let_in(pool).await? {
        return Ok(());
    }
    sqlx::query("UPDATE users SET let_in = 'as_member' WHERE id = $1")
        .bind(actor.id.0)
        .execute(pool)
        .await?;
    Ok(())
}

async fn keeps_let_in(pool: &PgPool) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM information_schema.columns
                         WHERE table_name = 'users' AND column_name = 'let_in')",
    )
    .fetch_one(pool)
    .await?)
}

async fn newcomer(
    pool: &PgPool,
    workspace: WorkspaceId,
    slug: &str,
    role: WorkspaceRole,
) -> anyhow::Result<Actor> {
    let name = format!("{}-{slug}", role.as_str());
    let actor = Actor::create(pool, &name, InstanceRole::User).await?;
    join(pool, workspace, &actor, role).await?;
    Ok(actor)
}

async fn group(
    pool: &PgPool,
    workspace: WorkspaceId,
    name: &str,
    members: &[&Actor],
) -> anyhow::Result<GroupId> {
    let id = GroupId::generate();
    sqlx::query("INSERT INTO groups (workspace_id, id, name) VALUES ($1, $2, $3)")
        .bind(workspace.0)
        .bind(id.0)
        .bind(name)
        .execute(pool)
        .await?;
    for member in members {
        sqlx::query(
            "INSERT INTO group_members (workspace_id, group_id, user_id) VALUES ($1, $2, $3)",
        )
        .bind(workspace.0)
        .bind(id.0)
        .bind(member.id.0)
        .execute(pool)
        .await?;
    }
    Ok(id)
}

async fn invite(
    pool: &PgPool,
    workspace: WorkspaceId,
    creator: &Actor,
) -> anyhow::Result<(InviteId, String)> {
    let id = InviteId::generate();
    let secret = InviteToken::from_bytes(&random_bytes(id.0));
    sqlx::query(
        "INSERT INTO invites (workspace_id, id, token_sha256, role, label, created_by, expires_at)
         VALUES ($1, $2, $3, 'member', 'Ana', $4, now() + interval '7 days')",
    )
    .bind(workspace.0)
    .bind(id.0)
    .bind(stored_hash(secret.expose()))
    .bind(creator.id.0)
    .execute(pool)
    .await?;
    Ok((id, secret.into()))
}

async fn token(
    pool: &PgPool,
    workspace: WorkspaceId,
    actor: &Actor,
    scope: TokenScope,
) -> anyhow::Result<(ApiTokenId, String)> {
    let id = ApiTokenId::generate();
    let secret = ApiTokenSecret::from_bytes(&random_bytes(id.0));
    sqlx::query(
        "INSERT INTO api_tokens
            (workspace_id, id, user_id, name, token_sha256, last_four, scope, expires_at)
         VALUES ($1, $2, $3, 'Script', $4, $5, $6, now() + interval '30 days')",
    )
    .bind(workspace.0)
    .bind(id.0)
    .bind(actor.id.0)
    .bind(stored_hash(secret.expose()))
    .bind(secret.last_four())
    .bind(scope.as_str())
    .execute(pool)
    .await?;
    if can_be_held_to_reading(pool).await? {
        let as_new = "UPDATE api_tokens SET mcp_writes_everywhere = scope <> 'read' WHERE id = $1";
        sqlx::query(as_new).bind(id.0).execute(pool).await?;
    }
    Ok((id, secret.into()))
}

/// Whether the tables are as they are now. Tests of a migration make a world in the tables of before.
async fn can_be_held_to_reading(pool: &PgPool) -> anyhow::Result<bool> {
    let column = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM information_schema.columns
           WHERE table_schema = current_schema() AND table_name = 'api_tokens'
             AND column_name = 'mcp_writes_everywhere')",
    );
    Ok(column.fetch_one(pool).await?)
}
