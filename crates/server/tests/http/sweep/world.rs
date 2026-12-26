//! Who calls, and how they prove it.

use std::ops::Deref;

use anyhow::{Result, bail, ensure};
use axum::http::header;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{self, Actor, Fixture, PageWorld};

use crate::support::Call;

/// The people and workspaces of [`fixtures::World`], which it can be used as, and pages in both. A
/// case finds the ids it needs in `a` and `pages`.
#[derive(Debug, Clone)]
pub(super) struct World {
    people: fixtures::World,
    /// In workspace A.
    pub(super) pages: PageWorld,
    pages_of_b: PageWorld,
}

impl Deref for World {
    type Target = fixtures::World;

    fn deref(&self) -> &Self::Target {
        &self.people
    }
}

impl World {
    /// Fills an empty database. The owner of both workspaces has full access to everything in either,
    /// so when they are refused, it is because an id is from the other one.
    pub(super) async fn create(db: &TestDb) -> Result<Self> {
        let people = fixtures::World::create(db).await?;
        let world = Self {
            pages: PageWorld::create(db, &people.a).await?,
            pages_of_b: PageWorld::create(db, &people.b).await?,
            people,
        };
        let both = world.both.id.0.to_string();
        for pages in [&world.pages, &world.pages_of_b] {
            // One list has to stay without anybody.
            let orphaned = pages.orphaned_list.0.to_string();
            db.run(
                "INSERT INTO access_grants (workspace_id, access_list_id, user_id, level)
                 SELECT l.workspace_id, l.id, $1::uuid, 40 FROM access_lists l
                   JOIN access_lists orphaned ON orphaned.workspace_id = l.workspace_id
                  WHERE orphaned.id = $2::uuid AND l.id <> orphaned.id",
                &[&both, &orphaned],
            )
            .await?;
        }
        Ok(world)
    }
}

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
    /// The server of a sign-in provider: without a cookie or an API token, and from no browser.
    Provider,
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
            "provider" => Self::Provider,
            "session" => Self::Session,
            "instance_admin" => Self::InstanceAdmin,
            "member" => Self::Member,
            "full_member" => Self::FullMember,
            "workspace_admin" => Self::WorkspaceAdmin,
            "workspace_owner" => Self::WorkspaceOwner,
            _ => bail!("unknown x-audience {word:?}"),
        })
    }

    /// Whether the route asks for neither a cookie nor an API token.
    pub(super) fn is_open(self) -> bool {
        matches!(self, Self::Public | Self::Provider)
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
            Self::Public | Self::Provider => Vec::new(),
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
            Self::Public | Self::Provider | Self::Session | Self::Member => Vec::new(),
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
    /// The `Cookie` header of a session.
    Cookie(String),
    /// The secret of an API token.
    Token(String),
}

impl Credential {
    pub(super) fn cookie(actor: &Actor) -> Self {
        Self::Cookie(actor.cookie())
    }

    pub(super) fn add_to(&self, call: Call) -> Call {
        match self {
            Self::None => call,
            Self::Cookie(cookie) => call.header(header::COOKIE, cookie),
            Self::Token(secret) => call.header(header::AUTHORIZATION, format!("Bearer {secret}")),
        }
    }
}

/// The same world with A and B exchanged, to ask a case for ids in B.
pub(super) fn swapped(world: &World) -> World {
    let (a, b) = (world.b.clone(), world.a.clone());
    World {
        people: fixtures::World {
            a,
            b,
            ..world.people.clone()
        },
        pages: world.pages_of_b.clone(),
        pages_of_b: world.pages.clone(),
    }
}

/// Every row of a workspace, to see whether something changed. The tables come from the catalog, so
/// a new one is looked at too. Only `last_used_at` is left out: using a token may change it.
///
/// Postgres puts the statement for each table together, because one from here has to be a literal.
pub(super) async fn tenant_rows(db: &TestDb, workspace: &Fixture) -> Result<Vec<Option<String>>> {
    let rows = db
        .texts(
            "SELECT c.relname || ' ' || query_to_xml(format(
                      'SELECT to_jsonb(t) - ''last_used_at'' AS r FROM %I t WHERE %I = %L ORDER BY 1',
                      c.relname, a.attname, $1), true, true, '')::text
               FROM pg_class c JOIN pg_attribute a ON a.attrelid = c.oid
              WHERE c.relnamespace = 'public'::regnamespace AND c.relkind = 'r'
                AND a.attname = CASE c.relname WHEN 'workspaces' THEN 'id' ELSE 'workspace_id' END
              ORDER BY c.relname",
            &[&workspace.id.0.to_string()],
        )
        .await?;
    ensure!(rows.len() > 6, "the catalog lists too few tables: {rows:?}");
    Ok(rows)
}
