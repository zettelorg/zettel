//! Everybody who asks: at a browser, and with a program.

use std::mem::replace;

use anyhow::{Context as _, Result};
use axum::http::{Method, header};
use serde_json::Value;
use tokio::runtime::Handle;
use tokio::task::spawn_blocking;
use uuid::Uuid;
use zettel_api::{SpaceId, TokenScope, WorkspaceRole};
use zettel_test_support::fixtures::{Actor, AssistantWorld, Fixture, World};
use zettel_test_support::{TestDb, until};

use super::truth::{EDIT, FULL, VIEW};
use crate::support::{Answer, App, Call};

#[derive(Debug, Clone)]
enum Credential {
    /// The `Cookie` header of a session.
    Cookie(String),
    /// An API token and its secret.
    Token(Uuid, String),
}

#[derive(Debug, Clone)]
pub(super) struct Caller {
    /// For what a failed test says.
    pub(super) name: String,
    pub(super) user: Uuid,
    credential: Credential,
    /// The most that may be done with a page: less than everything with a token.
    pub(super) ceiling: i16,
    /// The workspace of a token, whose owner may be in others.
    pub(super) only_with: Option<Uuid>,
    /// The space of a token that may go nowhere else.
    pub(super) only_in: Option<Uuid>,
    pub(super) runs_the_server: bool,
    /// The assistant of the server asks, with the session of this person.
    pub(super) is_assistant: bool,
}

impl Caller {
    fn at_a_browser(name: &str, actor: &Actor) -> Self {
        Self {
            name: name.to_owned(),
            user: actor.id.0,
            credential: Credential::Cookie(actor.cookie()),
            ceiling: FULL,
            only_with: None,
            only_in: None,
            runs_the_server: false,
            is_assistant: false,
        }
    }

    /// The assistant of the server, which asks for somebody who is at a browser. It reads and does nothing else.
    fn assistant_of(person: &Self) -> Self {
        Self {
            name: format!("the assistant of {}", person.name),
            ceiling: VIEW,
            is_assistant: true,
            ..person.clone()
        }
    }

    /// The API token of a program. It ends when its owner leaves the workspace, also if they come back.
    pub(super) fn token(&self) -> Option<Uuid> {
        match self.credential {
            Credential::Cookie(_) => None,
            Credential::Token(id, _) => Some(id),
        }
    }

    /// What a program signs in with.
    pub(super) fn secret(&self) -> Result<&str> {
        match &self.credential {
            Credential::Cookie(_) => anyhow::bail!("{} is no program", self.name),
            Credential::Token(_, secret) => Ok(secret),
        }
    }

    fn sign(&self, call: Call) -> Call {
        match &self.credential {
            Credential::Cookie(cookie) => call.header(header::COOKIE, cookie),
            Credential::Token(_, secret) => {
                call.header(header::AUTHORIZATION, format!("Bearer {secret}"))
            }
        }
    }

    pub(super) async fn send(
        &self,
        app: &App,
        method: Method,
        uri: &str,
        body: &Value,
    ) -> Result<Answer> {
        let asked = if self.is_assistant {
            app.as_the_assistant()
        } else {
            app.clone()
        };
        let call = self.sign(asked.call(method, uri));
        let call = if body.is_null() {
            call
        } else {
            call.json(body.to_string())
        };
        // The document says what clients get, and the assistant is none.
        let sent = if self.is_assistant {
            call.undescribed().await
        } else {
            call.send().await
        };
        sent.with_context(|| format!("{} asks for {uri}", self.name))
    }

    pub(super) async fn get(&self, app: &App, uri: &str) -> Result<Answer> {
        self.send(app, Method::GET, uri, &Value::Null).await
    }
}

/// Whom a test has read everything. That takes a while, so some tests are two: one has [`Readers::People`] and the other
/// [`Readers::Programs`], and between them they have everybody.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Readers {
    Everybody,
    /// Whoever is at a browser.
    People,
    /// Whoever has a token, and the assistant of the server.
    Programs,
}

impl Readers {
    fn have(self, caller: &Caller) -> bool {
        let is_a_program = caller.token().is_some() || caller.is_assistant;
        match self {
            Self::Everybody => true,
            Self::People => !is_a_program,
            Self::Programs => is_a_program,
        }
    }
}

/// Two workspaces, everybody who asks about them, and the groups of the first.
pub(super) struct Stage {
    pub(super) db: TestDb,
    pub(super) app: App,
    pub(super) world: World,
    pub(super) callers: Vec<Caller>,
    /// The assistant of the server for some of them. It reads with everybody, and is not among those who
    /// change something.
    pub(super) assistants: Vec<Caller>,
}

impl Stage {
    pub(super) fn readers(&self, readers: Readers) -> impl Iterator<Item = &Caller> {
        let everybody = self.callers.iter().chain(&self.assistants);
        everybody.filter(move |caller| readers.have(caller))
    }

    /// From now on the text of pages can be changed. Not before the pages are marked, which goes past the
    /// server.
    pub(super) async fn open_rooms(&mut self) -> Result<()> {
        self.app = App::with_rooms(&self.db).await?;
        Ok(())
    }

    /// Everything that the server still had to do for pages is done, and nothing does more by itself until
    /// [`Stage::open_rooms`]: it keeps versions of pages, and takes some of them away again, whenever it gets to it.
    pub(super) async fn close_rooms(&mut self) -> Result<()> {
        self.stop().await;
        // The next one finds what the one before has left undone.
        self.open_rooms().await?;
        // On a thread of its own, for the reason that `App::with_rooms` has.
        let (db, runtime) = (self.app.state()?.db().clone(), Handle::current());
        let waited = spawn_blocking(move || {
            runtime.block_on(until("no page is behind", async || {
                Ok(db.bodies_behind(None, 1).await?.is_empty())
            }))
        });
        waited.await??;
        self.stop().await;
        Ok(())
    }

    /// Leaves a server without rooms. The other one has to be gone for the next: until then the database is its own.
    async fn stop(&mut self) {
        let without = App::new(&self.db);
        replace(&mut self.app, without).stop().await;
    }

    /// Everybody at a browser. Programs follow with [`Stage::add_programs`], once there are spaces.
    pub(super) async fn new() -> Result<Self> {
        let db = TestDb::new().await?;
        let world = World::create(&db).await?;
        let a = &world.a;
        let mia = a.person(&db, "Mia", WorkspaceRole::Member).await?;
        let gil = a.person(&db, "Gil", WorkspaceRole::Guest).await?;
        let ada = a.person(&db, "Ada", WorkspaceRole::Admin).await?;
        a.group_of(&db, "Mixed", &[&a.member, &a.guest, &gil])
            .await?;
        let mut callers = Vec::new();
        for (name, actor) in [
            ("the owner", &a.owner),
            ("the admin", &a.admin),
            ("another admin", &ada),
            ("the member", &a.member),
            ("another member", &mia),
            ("the guest", &a.guest),
            ("another guest", &gil),
            ("the owner of both", &world.both),
            ("an outsider", &world.outsider),
            ("the admin of the server", &world.instance_admin),
            ("the member of B", &world.b.member),
        ] {
            callers.push(Caller::at_a_browser(name, actor));
        }
        for caller in &mut callers {
            caller.runs_the_server = caller.user == world.instance_admin.id.0;
        }
        let is_asked_for = |caller: &&Caller| {
            let people = [&a.owner, &a.member, &mia, &a.guest, &world.both];
            people.iter().any(|actor| actor.id.0 == caller.user)
        };
        let assistants = callers.iter().filter(is_asked_for);
        let assistants = assistants.map(Caller::assistant_of).collect();
        Ok(Self {
            app: App::new(&db),
            db,
            world,
            callers,
            assistants,
        })
    }

    /// Opens these spaces to the assistant, and has the member of A and the owner of both agree to where their
    /// text goes. The owner of each workspace has agreed, and nobody else: see `AssistantWorld`.
    pub(super) async fn let_the_assistant_read(&self, spaces: &[SpaceId]) -> Result<()> {
        for space in spaces {
            AssistantWorld::open(&self.db, *space).await?;
        }
        let agreed = "INSERT INTO ai_agreements (workspace_id, user_id, origin)
                      SELECT w.workspace_id, $1::uuid, c.origin
                        FROM ai_workspaces w JOIN ai_connections c ON c.id = w.connection_id
                       WHERE w.workspace_id = $2::uuid";
        let a = self.world.a.id.0.to_string();
        for actor in [&self.world.a.member, &self.world.both] {
            self.db.run(agreed, &[&actor.id.0.to_string(), &a]).await?;
        }
        Ok(())
    }

    /// Tokens of people in A: for all of it with every scope, and for `space` alone.
    pub(super) async fn add_programs(&mut self, space: SpaceId) -> Result<()> {
        let a = self.world.a.clone();
        for (actor, scope, only_in) in [
            (&a.owner, TokenScope::Admin, None),
            (&a.owner, TokenScope::Full, None),
            (&a.member, TokenScope::Read, None),
            (&a.member, TokenScope::Write, None),
            (&self.world.both.clone(), TokenScope::Read, None),
            (&a.owner, TokenScope::Read, Some(space)),
            (&a.member, TokenScope::Write, Some(space)),
        ] {
            self.add_program(&a, actor, scope, only_in).await?;
        }
        Ok(())
    }

    async fn add_program(
        &mut self,
        workspace: &Fixture,
        actor: &Actor,
        scope: TokenScope,
        only_in: Option<SpaceId>,
    ) -> Result<()> {
        let secret = match only_in {
            Some(space) => workspace.space_token(&self.db, actor, scope, space).await?,
            None => workspace.api_token(&self.db, actor, scope).await?,
        };
        let newest = "SELECT max(id::text) FROM api_tokens";
        let id = self.db.texts(newest, &[]).await?;
        let id = id.into_iter().flatten().next().context("no token")?;
        let mut callers = self.callers.iter();
        let owner = callers.find(|caller| caller.user == actor.id.0);
        let owner = owner.context("they are not on the stage")?;
        let where_to = if only_in.is_some() { "one space" } else { "A" };
        let program = Caller {
            name: format!(
                "a {} token for {where_to} of {}",
                scope.as_str(),
                owner.name
            ),
            credential: Credential::Token(id.parse()?, secret),
            ceiling: match scope {
                TokenScope::Read => VIEW,
                TokenScope::Write => EDIT,
                TokenScope::Full | TokenScope::Admin => FULL,
            },
            only_with: Some(workspace.id.0),
            only_in: only_in.map(|space| space.0),
            ..owner.clone()
        };
        self.callers.push(program);
        Ok(())
    }
}
