//! Who calls, and how they prove it.

use anyhow::{Result, bail};
use axum::http::header;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, Fixture, World};

use crate::support::Call;

/// Who a case is called by when it should succeed. In workspace A.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Caller {
    Nobody,
    InstanceAdmin,
    Owner,
    Admin,
    Member,
    Guest,
}

impl Caller {
    pub(super) fn actor(self, world: &World) -> Option<&Actor> {
        match self {
            Self::Nobody => None,
            Self::InstanceAdmin => Some(&world.instance_admin),
            Self::Owner => Some(&world.a.owner),
            Self::Admin => Some(&world.a.admin),
            Self::Member => Some(&world.a.member),
            Self::Guest => Some(&world.a.guest),
        }
    }
}

/// `x-audience`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Audience {
    Public,
    Session,
    InstanceAdmin,
    Member,
    FullMember,
    WorkspaceAdmin,
    WorkspaceOwner,
}

impl Audience {
    pub(super) fn read(word: &str) -> Result<Self> {
        Ok(match word {
            "public" => Self::Public,
            "session" => Self::Session,
            "instance_admin" => Self::InstanceAdmin,
            "member" => Self::Member,
            "full_member" => Self::FullMember,
            "workspace_admin" => Self::WorkspaceAdmin,
            "workspace_owner" => Self::WorkspaceOwner,
            _ => bail!("unknown x-audience {word:?}"),
        })
    }

    /// One person of every kind that may use the route.
    pub(super) fn inside(self, world: &World) -> Vec<&Actor> {
        let Fixture {
            owner,
            admin,
            member,
            guest,
            ..
        } = &world.a;
        match self {
            Self::Public => Vec::new(),
            Self::Session => vec![&world.outsider, guest],
            Self::InstanceAdmin => vec![&world.instance_admin],
            Self::Member => vec![guest, member, admin, owner],
            Self::FullMember => vec![member, admin, owner],
            Self::WorkspaceAdmin => vec![admin, owner],
            Self::WorkspaceOwner => vec![owner],
        }
    }

    /// People who are signed in, and who may know about the route, but may not use it.
    pub(super) fn outside(self, world: &World) -> Vec<&Actor> {
        let Fixture {
            admin,
            member,
            guest,
            ..
        } = &world.a;
        match self {
            Self::Public | Self::Session | Self::Member => Vec::new(),
            Self::InstanceAdmin => vec![&world.outsider, &world.a.owner],
            Self::FullMember => vec![guest],
            Self::WorkspaceAdmin => vec![guest, member],
            Self::WorkspaceOwner => vec![guest, member, admin],
        }
    }
}

#[derive(Debug)]
pub(super) enum Credential {
    None,
    /// The secret of a session.
    Session(String),
    /// The secret of an API token.
    Token(String),
}

impl Credential {
    pub(super) fn cookie(actor: &Actor) -> Self {
        Self::Session(actor.session_token.clone())
    }

    pub(super) fn add_to(&self, call: Call) -> Call {
        match self {
            Self::None => call,
            Self::Session(secret) => {
                call.header(header::COOKIE, format!("zettel_session={secret}"))
            }
            Self::Token(secret) => call.header(header::AUTHORIZATION, format!("Bearer {secret}")),
        }
    }
}

/// The same world with A and B exchanged, to ask a case for ids in B.
pub(super) fn swapped(world: &World) -> World {
    World {
        a: world.b.clone(),
        b: world.a.clone(),
        ..world.clone()
    }
}

/// Every row of a workspace as text, to see whether something changed. `last_used_at` is left out:
/// using a token is allowed to change it.
pub(super) async fn tenant_rows(db: &TestDb, workspace: &Fixture) -> Result<Vec<Option<String>>> {
    db.texts(
        "SELECT row(t.*)::text FROM workspaces t WHERE id = $1::uuid
         UNION ALL SELECT row(t.*)::text FROM memberships t WHERE workspace_id = $1::uuid
         UNION ALL SELECT row(t.*)::text FROM groups t WHERE workspace_id = $1::uuid
         UNION ALL SELECT row(t.*)::text FROM group_members t WHERE workspace_id = $1::uuid
         UNION ALL SELECT row(t.*)::text FROM invites t WHERE workspace_id = $1::uuid
         UNION ALL SELECT row(t.id, t.name, t.scope, t.expires_at)::text
                     FROM api_tokens t WHERE workspace_id = $1::uuid
         ORDER BY 1",
        &[&workspace.id.0.to_string()],
    )
    .await
}
