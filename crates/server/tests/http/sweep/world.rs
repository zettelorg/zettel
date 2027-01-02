//! Who calls, and how they prove it.

use std::collections::BTreeSet;
use std::ops::Deref;

use anyhow::{Context as _, Result, ensure};
use axum::http::{Method, header};
use serde_json::Value;
use zettel_api::{
    AiConversationId, ApiTokenSecret, CommentId, MarkdownBody, MarkdownVersion, NotificationId,
    NotificationKind, PageId, PageVersion, ParentRef, PublicReach, ThreadId, VersionId,
};
use zettel_ops::Audience;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{
    self, Actor, AssistantWorld, Bodies, BodyWorld, CommentWorld, Comments, DatabaseWorld,
    Databases, Fixture, ImportWorld, Imports, PageWorld, PublicLinks, PublicWorld, Stored,
    TagWorld, Tree, paragraph, words,
};

use crate::public::keep_address;
use crate::support::{App, Call};
use crate::tenancy::{send, uri};

/// The people and workspaces of [`fixtures::World`], which it can be used as, and pages with content in
/// both. A case finds the ids it needs in `a`, `pages`, `bodies`, `version`, `read`, `tags`, `databases`, `imports`,
/// `comments` and `talk`.
#[derive(Debug, Clone)]
pub(super) struct World {
    people: fixtures::World,
    /// In workspace A.
    pub(super) pages: PageWorld,
    pages_of_b: PageWorld,
    /// What is on `pages`.
    pub(super) bodies: BodyWorld,
    bodies_of_b: BodyWorld,
    /// An older version of `child`.
    pub(super) version: VersionId,
    version_of_b: VersionId,
    /// Of the text of `extended`, for whoever reads it in parts.
    pub(super) read: MarkdownVersion,
    /// On `pages`.
    pub(super) tags: TagWorld,
    tags_of_b: TagWorld,
    /// Below `pages`: `tasks`, which everybody but the guest edits, and `reading`, which everybody reads.
    pub(super) databases: DatabaseWorld,
    databases_of_b: DatabaseWorld,
    /// None of them runs, so another one can be started.
    pub(super) imports: ImportWorld,
    imports_of_b: ImportWorld,
    pub(super) assistant: AssistantWorld,
    assistant_of_b: AssistantWorld,
    /// Of the member, with one question that was answered from `child`.
    pub(super) conversation: AiConversationId,
    conversation_of_b: AiConversationId,
    /// That question.
    pub(super) turn: String,
    turn_of_b: String,
    /// Beside `pages`, and by a link for everybody.
    pub(super) public: Public,
    public_of_b: Public,
    /// On `pages`.
    pub(super) comments: CommentWorld,
    comments_of_b: CommentWorld,
    pub(super) talk: Talk,
    talk_of_b: Talk,
    pub(super) told: Told,
    told_of_b: Told,
}

/// A thread on `child`, where a program for the space may write: whoever owns both workspaces began it, and the
/// member answered.
#[derive(Debug, Clone, Copy)]
pub(super) struct Talk {
    pub(super) thread: ThreadId,
    /// By the owner of both workspaces, whom the tokens of the sweep belong to.
    pub(super) first: CommentId,
    /// By the member.
    answer: CommentId,
}

/// What whoever owns both workspaces was told, and has not read: of `shared` and of `restricted` first, which are
/// not in the space `team`, and then of `child`, which is. Everybody else was told of that one too.
#[derive(Debug, Clone)]
pub(super) struct Told {
    about: Vec<(PageId, NotificationId)>,
}

impl Told {
    async fn create(
        db: &TestDb,
        (workspace, both): (&Fixture, &Actor),
        pages: &PageWorld,
        (said, talk): (&CommentWorld, &Talk),
    ) -> Result<Self> {
        let comments = Comments::new(db, workspace);
        let member = &workspace.member;
        let (shared, restricted, child) = (pages.shared, pages.restricted, pages.child);
        let (thread, first) = comments
            .thread(shared, member, &words("Is this the final list?"))
            .await?;
        let mut about = Vec::new();
        for (kind, at) in [
            (NotificationKind::PageComment, (shared, thread, first)),
            (
                NotificationKind::CommentMention,
                (restricted, said.secret, said.secret_comment),
            ),
            (NotificationKind::Reply, (child, talk.thread, talk.answer)),
        ] {
            let told = comments.tell(at, both, kind, member).await?;
            about.push((at.0, told));
        }
        let at = (child, talk.thread, talk.answer);
        for other in [&workspace.owner, &workspace.admin, &workspace.guest] {
            let kind = NotificationKind::CommentMention;
            comments.tell(at, other, kind, member).await?;
        }
        Ok(Self { about })
    }

    /// The notification about a page, or one that there is not.
    pub(super) fn of(&self, page: PageId) -> NotificationId {
        let found = self.about.iter().find(|(about, _)| *about == page);
        found.map_or_else(NotificationId::generate, |(_, told)| *told)
    }
}

impl Talk {
    async fn create(
        db: &TestDb,
        workspace: &Fixture,
        pages: &PageWorld,
        both: &Actor,
    ) -> Result<Self> {
        let comments = Comments::new(db, workspace);
        let child = pages.child;
        let (thread, first) = comments
            .thread(child, both, &words("Is the budget final?"))
            .await?;
        let member = &workspace.member;
        let answer = comments
            .answer((child, thread), member, &words("Not before Friday."))
            .await?;
        Ok(Self {
            thread,
            first,
            answer,
        })
    }
}

/// Pages with a public link, and the secret of one of a database that shows its values.
#[derive(Debug, Clone)]
pub(super) struct Public(PublicWorld, String);

impl Deref for Public {
    type Target = PublicWorld;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Public {
    /// `tasks` gets a second row that is being done, for a list that goes on after the first.
    async fn create(
        db: &TestDb,
        workspace: &Fixture,
        (pages, databases): (&PageWorld, &DatabaseWorld),
    ) -> Result<Self> {
        let public = PublicWorld::create(db, workspace, pages).await?;
        let page_id = databases.tasks;
        let tree = Tree::new(db, workspace);
        let row = tree
            .page(ParentRef::Page { page_id }, "Weed the paths")
            .await?;
        let doing = Stored::Option(databases.doing);
        let values = Databases::new(db, workspace);
        values.value(row, databases.status, doing).await?;
        let shows = PublicReach::PageBelowAndValues;
        let links = PublicLinks::new(db, workspace);
        let link = links.publish(page_id, &workspace.owner, shows);
        Ok(Self(public, link.await?))
    }

    /// Of the link of `tasks`.
    pub(super) fn values_secret(&self) -> &str {
        &self.1
    }

    /// The secret of the link in every place where the secret of somebody who is signed in goes.
    pub(super) fn shown_as_a_credential(&self) -> [Credential; 3] {
        let secret = &self.secret;
        // As an API token of the same bytes is written, checksum and all.
        let byte = |at: usize| u8::from_str_radix(&secret[2 * at..2 * at + 2], 16).unwrap_or(0);
        let token = ApiTokenSecret::from_bytes(&std::array::from_fn(byte));
        [
            Credential::Cookie(format!("zettel_session={secret}")),
            Credential::Token(secret.clone()),
            Credential::Token(token.expose().to_owned()),
        ]
    }
}

impl Deref for World {
    type Target = fixtures::World;

    fn deref(&self) -> &Self::Target {
        &self.people
    }
}

/// The one question of a conversation, by its id.
async fn question_of(db: &TestDb, conversation: AiConversationId) -> Result<String> {
    let sql = "SELECT id::text FROM ai_turns WHERE conversation_id = $1::uuid";
    let found = db.texts(sql, &[&conversation.0.to_string()]).await?;
    found.into_iter().flatten().next().context("no question")
}

impl World {
    /// The member's link of the restricted page gets an address that the server keeps, in both workspaces, so
    /// that the route which shows it again has one to show. The links of the open page keep theirs from the
    /// fixture, of which nothing is kept.
    async fn keep_an_address(&mut self, db: &TestDb) -> Result<()> {
        let app = App::new(db);
        let (a, b) = (self.people.a.clone(), self.people.b.clone());
        for (workspace, page, public) in [
            (&a, self.pages.restricted, &mut self.public),
            (&b, self.pages_of_b.restricted, &mut self.public_of_b),
        ] {
            let link = (page, public.0.restricted_link);
            let secret = keep_address(&app, workspace, &workspace.member, link).await?;
            public.0.restricted_secret = secret;
        }
        Ok(())
    }

    /// Fills an empty database. The owner of both workspaces has full access to everything in either,
    /// so when they are refused, it is because an id is from the other one.
    pub(super) async fn create(db: &TestDb) -> Result<Self> {
        let people = fixtures::World::create(db).await?;
        let pages = PageWorld::create(db, &people.a).await?;
        let pages_of_b = PageWorld::create(db, &people.b).await?;
        let assistant = AssistantWorld::create(db, &people.a).await?;
        let assistant_of_b = AssistantWorld::create(db, &people.b).await?;
        let (member, member_of_b) = (&people.a.member, &people.b.member);
        // Whoever has asked something has agreed to where it went.
        assistant.agree(db, &people.a, member).await?;
        assistant_of_b.agree(db, &people.b, member_of_b).await?;
        // The text of a page may go there.
        AssistantWorld::open(db, pages.team.id).await?;
        AssistantWorld::open(db, pages_of_b.team.id).await?;
        let comments = CommentWorld::create(db, &people.a, &pages).await?;
        let comments_of_b = CommentWorld::create(db, &people.b, &pages_of_b).await?;
        let talk = Talk::create(db, &people.a, &pages, &people.both).await?;
        let talk_of_b = Talk::create(db, &people.b, &pages_of_b, &people.both).await?;
        // Until the pages have their text.
        let nothing = PageVersion::from([0; PageVersion::BYTES]);
        let conversation = AssistantWorld::talk(db, &people.a, member, pages.child).await?;
        let conversation_of_b =
            AssistantWorld::talk(db, &people.b, member_of_b, pages_of_b.child).await?;
        let databases = DatabaseWorld::create(db, &people.a, &pages).await?;
        let databases_of_b = DatabaseWorld::create(db, &people.b, &pages_of_b).await?;
        let (in_a, in_b) = ((&people.a, &people.both), (&people.b, &people.both));
        let mut world = Self {
            conversation,
            conversation_of_b,
            turn: question_of(db, conversation).await?,
            turn_of_b: question_of(db, conversation_of_b).await?,
            told: Told::create(db, in_a, &pages, (&comments, &talk)).await?,
            told_of_b: Told::create(db, in_b, &pages_of_b, (&comments_of_b, &talk_of_b)).await?,
            bodies: BodyWorld::create(db, &people.a, &pages).await?,
            bodies_of_b: BodyWorld::create(db, &people.b, &pages_of_b).await?,
            version: older_version(db, &people.a, &pages).await?,
            version_of_b: older_version(db, &people.b, &pages_of_b).await?,
            read: MarkdownVersion::unread(nothing),
            tags: TagWorld::create(db, &people.a, &pages).await?,
            tags_of_b: TagWorld::create(db, &people.b, &pages_of_b).await?,
            databases,
            databases_of_b,
            imports: imports(db, &people.a, &pages).await?,
            imports_of_b: imports(db, &people.b, &pages_of_b).await?,
            assistant,
            assistant_of_b,
            public: Public::create(db, &people.a, (&pages, &databases)).await?,
            public_of_b: Public::create(db, &people.b, (&pages_of_b, &databases_of_b)).await?,
            comments,
            comments_of_b,
            talk,
            talk_of_b,
            pages,
            pages_of_b,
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
        // So that nobody sees an empty log.
        let a = world.a.id.0.to_string();
        db.run(
            "INSERT INTO audit_log (workspace_id, id, actor_id, action, via)
             VALUES ($1::uuid, uuidv7(), $2::uuid, 'workspace_renamed', 'session')",
            &[&a, &both],
        )
        .await?;
        db.run(
            "INSERT INTO instance_audit_log (id, actor_id, action)
             VALUES (uuidv7(), $1::uuid, 'password_reset')",
            &[&both],
        )
        .await?;
        // A rule of the admin of the server, for a group of a sign-in provider that there is not.
        db.run(
            "INSERT INTO sso_rules (id, gives, provider_group, workspace_slug, role, follows)
             VALUES (uuidv7(), 'workspace', 'family', 'a', 'member', TRUE)",
            &[],
        )
        .await?;
        world.keep_an_address(db).await?;
        world.read = version_read(db, &world.people.a, world.pages.extended).await?;
        Ok(world)
    }
}

/// The heading of the page that every reader is asked about, as a query.
pub(super) const EVERYTHING: &str = "heading=A%20page%20of%20everything";

/// What comes with the text under the heading that the case for it asks for.
async fn version_read(db: &TestDb, workspace: &Fixture, page: PageId) -> Result<MarkdownVersion> {
    let text = uri(
        workspace,
        &format!("/pages/{}/markdown?{EVERYTHING}", page.0),
    );
    let reader = &workspace.member;
    let read = send(&App::new(db), reader, Method::GET, &text, Value::Null).await?;
    Ok(read.json::<MarkdownBody>()?.version)
}

async fn imports(db: &TestDb, workspace: &Fixture, pages: &PageWorld) -> Result<ImportWorld> {
    let made = ImportWorld::create(db, workspace, pages).await?;
    Imports::new(db, workspace).finish(made.running).await?;
    Ok(made)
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
    /// An owner of both workspaces, who has full access to everything, and whose tokens the sweep tries. For what
    /// only its author may do.
    Both,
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
            Self::Both => Some(&world.both),
        }
    }
}

/// Whether a route with this audience asks for neither a cookie nor an API token. `None` is the server of
/// a sign-in provider, which comes from no browser and has neither.
pub(super) fn is_open(audience: Option<Audience>) -> bool {
    matches!(audience, None | Some(Audience::Public))
}

/// One person of every kind that may use the route.
pub(super) fn inside(audience: Option<Audience>, world: &World) -> Vec<&Actor> {
    let Fixture {
        owner,
        admin,
        member,
        guest,
        ..
    } = &world.a;
    match audience {
        None | Some(Audience::Public | Audience::Token) => Vec::new(),
        Some(Audience::Session) => vec![&world.outsider, guest],
        Some(Audience::InstanceAdmin) => vec![&world.instance_admin],
        Some(Audience::WorkspaceMaker) => {
            vec![&world.instance_admin, &world.outsider, member, owner]
        }
        Some(Audience::Member) => vec![guest, member, admin, owner],
        Some(Audience::FullMember) => vec![member, admin, owner],
        Some(Audience::WorkspaceAdmin) => vec![admin, owner],
        Some(Audience::WorkspaceOwner) => vec![owner],
    }
}

/// People who are signed in, and who may know about the route, but may not use it.
pub(super) fn outside(audience: Option<Audience>, world: &World) -> Vec<&Actor> {
    let Fixture {
        owner,
        admin,
        member,
        guest,
        ..
    } = &world.a;
    match audience {
        // `makers.rs` has them, and a server where only admins make workspaces.
        Some(Audience::WorkspaceMaker) => Vec::new(),
        None | Some(Audience::Public | Audience::Session | Audience::Member) => Vec::new(),
        Some(Audience::InstanceAdmin) => vec![&world.outsider, owner],
        Some(Audience::FullMember) => vec![guest],
        Some(Audience::WorkspaceAdmin) => vec![guest, member],
        Some(Audience::WorkspaceOwner) => vec![guest, member, admin],
        // A program may, and not even the person who made its token.
        Some(Audience::Token) => vec![&world.outsider, guest, owner],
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

async fn older_version(db: &TestDb, workspace: &Fixture, pages: &PageWorld) -> Result<VersionId> {
    let bodies = Bodies::new(db, workspace).await?;
    let draft = [paragraph("A draft")];
    bodies.older_version(pages.child, &draft).await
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
        bodies: world.bodies_of_b.clone(),
        bodies_of_b: world.bodies.clone(),
        version: world.version_of_b,
        version_of_b: world.version,
        read: world.read,
        tags: world.tags_of_b,
        tags_of_b: world.tags,
        databases: world.databases_of_b,
        databases_of_b: world.databases,
        imports: world.imports_of_b,
        imports_of_b: world.imports,
        assistant: world.assistant_of_b,
        assistant_of_b: world.assistant,
        conversation: world.conversation_of_b,
        conversation_of_b: world.conversation,
        turn: world.turn_of_b.clone(),
        turn_of_b: world.turn.clone(),
        public: world.public_of_b.clone(),
        public_of_b: world.public.clone(),
        comments: world.comments_of_b,
        comments_of_b: world.comments,
        talk: world.talk_of_b,
        talk_of_b: world.talk,
        told: world.told_of_b.clone(),
        told_of_b: world.told.clone(),
    }
}

/// Every row there is, each with the name of its table. Without the times that a request may leave behind
/// whatever it does, and how often a public link was opened.
pub(super) async fn all_rows(db: &TestDb) -> Result<BTreeSet<String>> {
    let rows = db
        .texts(
            "SELECT c.relname || ' ' || row::text
               FROM pg_class c, unnest(xpath('//r/text()', query_to_xml(format(
                      'SELECT to_jsonb(t) - ''last_used_at'' - ''last_seen_at'' - ''opened'' - ''last_opened_at'' AS r
                         FROM %I t',
                      c.relname), true, false, ''))) AS row
              WHERE c.relnamespace = 'public'::regnamespace AND c.relkind = 'r'",
            &[],
        )
        .await?;
    ensure!(rows.len() > 50, "the world has too few rows: {rows:?}");
    Ok(rows.into_iter().flatten().collect())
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
