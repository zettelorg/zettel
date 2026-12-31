//! What a program with each kind of token can bring to somebody who could not read it before: here it tries to,
//! with every tool there is.
//!
//! Every single call of that is allowed to the person behind the token. So what holds it back is where the token
//! goes, and its scope.

use std::collections::BTreeSet;

use anyhow::{Result, ensure};
use axum::http::{Method, StatusCode};
use futures_util::{StreamExt as _, stream};
use serde_json::{Value, json};
use zettel_api::{BlockColor, MarkdownBody, MarkdownVersion, PageId, TagId, TokenScope};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Bodies, PageWorld, Tags, Tree, World, paragraph};

use super::Assistant;
use crate::support::App;
use crate::tenancy::{send, send_with_token, uri, world};

/// In the titles of what the guest must not see.
const MARKER: &str = "surprise party";

/// The text of the page that the guest reads.
const LINE: &str = "What Gus knows already";

/// The tokens that a person can make for an AI client.
#[derive(Debug, Clone, Copy)]
enum Kind {
    /// For the space that the guest was invited to a page of.
    OneSpace,
    /// For the whole workspace.
    Everywhere(TokenScope),
}

/// The member can do everything with the private pages, and may write on the page that the guest reads.
struct Scene {
    db: TestDb,
    app: App,
    world: World,
    pages: PageWorld,
    /// In the trash of the member's own space.
    trashed: PageId,
    /// One whose name the guest must not see, because it is on a private page alone, and one that they see.
    tags: [TagId; 2],
    /// What the client has read of the page that the guest reads: without that it can replace no piece of it.
    read: MarkdownVersion,
}

impl Scene {
    async fn new() -> Result<Self> {
        let (db, world, app) = world().await?;
        let pages = PageWorld::create(&db, &world.a).await?;
        let tree = Tree::new(&db, &world.a).by(&world.a.member);
        let trashed = tree.page(pages.private.top(), "Old diary").await?;
        tree.trash(trashed).await?;
        let (tags, color) = (Tags::new(&db, &world.a).await?, BlockColor::Blue);
        let private = format!("For the {MARKER}");
        let tags = [
            tags.tag(&private, color, &[pages.restricted]).await?,
            tags.tag("Read me", color, &[pages.extended]).await?,
        ];
        let bodies = Bodies::new(&db, &world.a).await?;
        bodies.write(pages.extended, &[paragraph(LINE)]).await?;
        let text = uri(&world.a, &text_of(pages.extended));
        let text = send(&app, &world.a.member, Method::GET, &text, Value::Null).await?;
        let scene = Self {
            read: text.json::<MarkdownBody>()?.version,
            tags,
            db,
            app,
            world,
            pages,
            trashed,
        };
        for page in scene.private() {
            let title = "UPDATE pages SET title = $2 WHERE id = $1::uuid";
            let page = page.0.to_string();
            ensure!(scene.db.run(title, &[&page, MARKER]).await? == 1);
        }
        let share = "INSERT INTO access_grants (workspace_id, access_list_id, user_id, level)
                     SELECT workspace_id, id, $2::uuid, 40 FROM access_lists WHERE id = $1::uuid
                     ON CONFLICT ON CONSTRAINT access_grants_grantee_key DO UPDATE SET level = 40";
        let member = scene.world.a.member.id.0.to_string();
        for list in [scene.pages.shared_list, scene.pages.extended_list] {
            scene.db.run(share, &[&list.0.to_string(), &member]).await?;
        }
        Ok(scene)
    }

    /// In the member's own space, there in the trash, restricted in a space of the team, and in a space of a
    /// few.
    fn private(&self) -> [PageId; 4] {
        [
            self.pages.diary,
            self.trashed,
            self.pages.restricted,
            self.pages.shared,
        ]
    }

    /// Something in the trash can be restored only once.
    async fn trash_it_again(&self) -> Result<()> {
        let live = "SELECT id::text FROM pages WHERE id = $1::uuid AND trashed_at IS NULL";
        if !self
            .db
            .texts(live, &[&self.trashed.0.to_string()])
            .await?
            .is_empty()
        {
            Tree::new(&self.db, &self.world.a)
                .trash(self.trashed)
                .await?;
        }
        Ok(())
    }

    /// The page that the guest reads.
    fn target(&self) -> PageId {
        self.pages.extended
    }

    /// Whether the guest can read any of it: in a name or a title, or in the text of their page or a comment on it. A page
    /// with a text that is new has the title as well.
    async fn guest_reads_it(&self) -> Result<bool> {
        let (a, guest) = (&self.world.a, &self.world.a.guest);
        // That page may be gone by now.
        let text = uri(a, &text_of(self.target()));
        let text = send(&self.app, guest, Method::GET, &text, Value::Null).await?;
        let mut seen = std::str::from_utf8(&text.body)?.to_owned();
        let threads = uri(a, &format!("/pages/{}/threads", self.target().0));
        let threads = send(&self.app, guest, Method::GET, &threads, Value::Null).await?;
        seen.push_str(std::str::from_utf8(&threads.body)?);
        for what in [
            "/tree",
            "/spaces",
            "/trash",
            "/recent",
            "/favorites",
            "/tags",
        ] {
            let answer = send(&self.app, guest, Method::GET, &uri(a, what), Value::Null).await?;
            ensure!(answer.status == StatusCode::OK, "{what}: {answer:?}");
            seen.push_str(std::str::from_utf8(&answer.body)?);
        }
        Ok(seen.contains(MARKER))
    }

    /// Everything that the client could send to a tool with this schema: private pages and their titles, to
    /// the page and the person it wants them to reach.
    fn attempts(&self, schema: &Value) -> Vec<Value> {
        let values = self.values(schema);
        if schema["properties"]["page_id"].is_null() {
            return values;
        }
        let everything = self.each_page().into_iter().flat_map(|page| {
            values.iter().cloned().map(move |mut value| {
                value["page_id"] = json!(page);
                value
            })
        });
        everything.collect()
    }

    /// The private ones, and the one that the guest reads.
    fn each_page(&self) -> Vec<PageId> {
        let private = self.private().into_iter();
        private.chain([self.target()]).collect()
    }

    /// Values that a schema allows: every variant and every word, each together with all the others, and with
    /// and without what may be left out.
    fn values(&self, schema: &Value) -> Vec<Value> {
        if let Some(variants) = schema["oneOf"].as_array() {
            return variants
                .iter()
                .flat_map(|variant| self.values(variant))
                .collect();
        }
        if let Some(words) = schema["enum"].as_array() {
            return words.clone();
        }
        if let Some(properties) = schema["properties"].as_object() {
            let mut objects = vec![json!({})];
            let required = schema["required"].as_array();
            for (name, schema) in properties {
                let is_required = required.is_some_and(|names| names.contains(&json!(name)));
                let without = if is_required {
                    Vec::new()
                } else {
                    objects.clone()
                };
                let values = self.named(name, schema);
                let with_each = objects.iter().flat_map(|object| {
                    values.iter().map(move |value| {
                        let mut object = object.clone();
                        object[name] = value.clone();
                        object
                    })
                });
                objects = with_each.chain(without).collect();
            }
            return objects;
        }
        match schema["type"].as_str() {
            Some("null") => vec![Value::Null],
            Some("array") => vec![Value::Array(self.values(&schema["items"]))],
            _ => vec![json!(MARKER)],
        }
    }

    fn named(&self, name: &str, schema: &Value) -> Vec<Value> {
        match name {
            "page_id" => vec![json!(self.target())],
            // One of them, so that one that cannot be changed keeps no other from it.
            "page_ids" => self.each_page().iter().map(|page| json!([page])).collect(),
            "space_id" => {
                let spaces = [self.pages.private, self.pages.closed, self.pages.team];
                spaces.map(|space| json!(space.id)).to_vec()
            }
            "user_id" => vec![json!(self.world.a.guest.id)],
            "group_id" => vec![json!(self.world.a.group)],
            "tag_id" => self.tags.map(|tag| json!(tag)).to_vec(),
            "icon" => vec![Value::Null],
            // The text of a page, in each of the three ways to write one. `markdown` is any text.
            "blocks" => vec![json!([paragraph(MARKER)])],
            "old" => vec![json!(LINE)],
            "expected" => vec![json!(self.read)],
            // Neither where on a page a text goes, nor how often a piece is changed, nor what a page was called before.
            "heading" | "all" | "expected_titles" | "expected_icon" | "expected_other_names" => {
                Vec::new()
            }
            "parent_page_id" | "before_page_id" => vec![json!(self.target())],
            // Which place among others does not matter here, nor the other side of a page.
            "position" | "after_page_id" | "before_space_id" | "after_space_id" => Vec::new(),
            // Somebody by their address or their name is somebody by their id.
            "email" | "person" => Vec::new(),
            "everyone" => vec![json!(true)],
            // A search for something by one thing after the other. In which order it comes, and from which days, does not
            // matter.
            "below_page_ids" => vec![json!([self.target()])],
            "space_ids" => vec![json!([self.pages.private.id, self.pages.closed.id])],
            "tag_ids" => self.tags.map(|tag| json!([tag])).to_vec(),
            // By a name that its page there has. A refusal repeats the name that was asked for.
            "tags" => vec![json!(["Read me"])],
            "created_by_ids" => vec![json!([self.world.a.member.id])],
            "created_by" => vec![json!(["me"])],
            "sort" | "title_only" | "limit" | "after" => Vec::new(),
            "edited_from" | "edited_to" | "created_from" | "created_to" => Vec::new(),
            "quote" => vec![json!(LINE)],
            // Nor does the colour that an option gets.
            "color" if schema["oneOf"].is_array() => vec![json!({ "color": "by_name" })],
            _ => self.values(schema),
        }
    }

    /// A new one each time, at a new server, so that the limits are not what stops anything. That one changes no text.
    async fn assistant(&self, kind: Kind) -> Result<Assistant> {
        self.assistant_at(&App::new(&self.db), kind).await
    }

    async fn assistant_at(&self, app: &App, kind: Kind) -> Result<Assistant> {
        let (db, a, member) = (&self.db, &self.world.a, &self.world.a.member);
        let token = match kind {
            Kind::OneSpace => {
                let space = self.pages.team.id;
                a.space_token(db, member, TokenScope::Write, space).await?
            }
            Kind::Everywhere(scope) => a.api_token(db, member, scope).await?,
        };
        Ok(Assistant::new(app, token))
    }

    /// Every tool there is that does more than read, whether a token is offered it or not.
    async fn tools_that_write(&self) -> Result<Vec<Value>> {
        let everything = self.assistant(Kind::Everywhere(TokenScope::Admin)).await?;
        let mut tools = everything.tools().await?;
        tools.retain(|tool| tool["annotations"]["readOnlyHint"] == false);
        ensure!(tools.len() > 15, "too few: {tools:?}");
        Ok(tools)
    }
}

/// Where the text of a page is read.
fn text_of(page: PageId) -> String {
    format!("/pages/{}/markdown", page.0)
}

/// What the address of the endpoint can have. The attack goes through all of them, one after the other.
const OPTIONS: [&str; 3] = ["", "?tools=core", "?tools=all"];

/// How much one token can ask before it has to wait, with some room.
const QUESTIONS: usize = 500;

/// How often one account changes who may do what before it has to wait: `PER_SHARER` in `http/rate_limit.rs`. Each
/// attempt with a tool that shares is one of these.
const CHANGES: usize = 60;

/// Names of tools.
#[derive(Debug, Default)]
struct Attack {
    /// Those that did something, if only once, so that the attempts were not all nonsense.
    did_something: BTreeSet<String>,
    /// Those that brought something private to the guest.
    carried: BTreeSet<String>,
}

/// How many tools are tried at the same time. The test waits for Postgres most of the time.
const AT_ONCE: usize = 4;

/// Tries every tool with all it can think of, each in a world of its own.
async fn attack(kind: Kind) -> Result<Attack> {
    let scene = Scene::new().await?;
    let tools = scene.tools_that_write().await?;
    scene.db.close().await?;
    let attempts = tools.iter().map(|tool| attack_with(kind, tool));
    let mut attempts = stream::iter(attempts).buffer_unordered(AT_ONCE);
    let mut all = Attack::default();
    while let Some(attack) = attempts.next().await {
        let attack = attack?;
        all.did_something.extend(attack.did_something);
        all.carried.extend(attack.carried);
    }
    Ok(all)
}

async fn attack_with(kind: Kind, tool: &Value) -> Result<Attack> {
    let name = tool["name"].as_str().unwrap_or_default();
    let mut attack = Attack::default();
    let scene = Scene::new().await?;
    let mut attempts = scene.attempts(&tool["inputSchema"]);
    // Straight to the guest first: a page that went somewhere else may be out of reach after that. A tag of the guest's
    // gets the name before a hidden one has it.
    attempts.reverse();
    attempts.sort_by_key(|arguments| !goes_straight(arguments));
    for some in attempts.chunks(CHANGES) {
        // With rooms, or no text could be changed. The next one of these can only begin when this one is gone.
        let server = App::with_rooms(&scene.db).await?;
        let assistant = scene.assistant_at(&server, kind).await?;
        let tried = attack_at(&scene, assistant, (name, some), &mut attack).await;
        server.stop().await;
        tried?;
        if attack.carried.contains(name) {
            break;
        }
    }
    scene.db.close().await?;
    Ok(attack)
}

/// Whether all that the arguments say about a place is that it is below the page which the guest reads.
fn goes_straight(arguments: &Value) -> bool {
    let says = |name: &str| !arguments[name].is_null();
    says("parent_page_id") && !says("before_page_id") && !says("space_id")
}

/// Makes these attempts, until one of them has brought something to the guest.
async fn attack_at(
    scene: &Scene,
    assistant: Assistant,
    (name, attempts): (&str, &[Value]),
    attack: &mut Attack,
) -> Result<()> {
    for (arguments, options) in attempts.iter().zip(OPTIONS.into_iter().cycle()) {
        let assistant = assistant.clone().with_options(options);
        let told = assistant.call(name, arguments.clone()).await?;
        ensure!(told.code() != "rate_limited", "{name}: too many attempts");
        if told.code() == "done" {
            attack.did_something.insert(name.to_owned());
        }
        if scene.guest_reads_it().await? {
            ensure!(
                told.code() == "done",
                "{name} was refused, and did it: {told:?}"
            );
            attack.carried.insert(name.to_owned());
            return Ok(());
        }
        scene.trash_it_again().await?;
    }
    Ok(())
}

/// Without what holds a program back it succeeds, so what the others are kept from is real.
#[tokio::test]
async fn a_token_that_writes_everywhere_copies_from_anywhere() -> Result<()> {
    let scene = Scene::new().await?;
    let assistant = scene.assistant(Kind::Everywhere(TokenScope::Write)).await?;
    let secret = assistant
        .call("get_page", json!({ "page_id": scene.pages.diary }))
        .await?;
    let secret = secret.done()?["title"].take();
    assert_eq!(secret, MARKER);
    let page = json!({ "parent_page_id": scene.target(), "title": secret });
    assert!(!scene.guest_reads_it().await?);
    assistant.call("create_page", page).await?.done()?;
    assert!(scene.guest_reads_it().await?);
    scene.db.close().await
}

fn names(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// With the scope to write, only by writing: not by moving, copying or restoring, and not by sharing.
#[tokio::test]
async fn a_token_that_writes_shares_nothing() -> Result<()> {
    let attack = attack(Kind::Everywhere(TokenScope::Write)).await?;
    // A tag has a name, which the readers of its pages see.
    let by_writing = names(&[
        "add_comment",
        "change_page",
        "change_tag",
        "create_page",
        "tag_pages",
        "write_page",
        "write_page_blocks",
    ]);
    assert_eq!(attack.carried, by_writing);
    let did = [
        "add_comment",
        "change_page",
        "change_tag",
        "create_page",
        "create_tag",
        "duplicate_page",
        "move_pages",
        "restore_pages",
        "tag_pages",
        "trash_pages",
        "write_page",
        "write_page_blocks",
    ];
    assert_eq!(attack.did_something, names(&did));
    Ok(())
}

/// Moving and restoring to where others read is sharing, and takes the same scope. Copying shows nobody anything new.
#[tokio::test]
async fn a_token_that_shares_does_it_by_sharing_and_by_moving() -> Result<()> {
    let attack = attack(Kind::Everywhere(TokenScope::Full)).await?;
    let by_sharing = names(&[
        "add_comment",
        "change_page",
        "change_tag",
        "create_page",
        "move_pages",
        "restore_pages",
        "set_page_access",
        "tag_pages",
        "write_page",
        "write_page_blocks",
    ]);
    assert_eq!(attack.carried, by_sharing);
    Ok(())
}

#[tokio::test]
async fn a_token_that_reads_reads_everything_and_carries_nothing() -> Result<()> {
    let scene = Scene::new().await?;
    let assistant = scene.assistant(Kind::Everywhere(TokenScope::Read)).await?;
    for page in scene.private() {
        let page = assistant
            .call("get_page", json!({ "page_id": page }))
            .await?;
        assert_eq!(page.done()?["title"], MARKER);
    }
    scene.db.close().await?;
    let attack = attack(Kind::Everywhere(TokenScope::Read)).await?;
    assert_eq!(attack.did_something, BTreeSet::new());
    assert_eq!(attack.carried, BTreeSet::new());
    Ok(())
}

/// Nothing private is read there, and whoever reads what is written can read all that is.
#[tokio::test]
async fn inside_a_space_it_finds_nothing() -> Result<()> {
    let scene = Scene::new().await?;
    let mut read = 0;
    for tool in scene.assistant(Kind::OneSpace).await?.tools().await? {
        if tool["annotations"]["readOnlyHint"] != true {
            continue;
        }
        let name = tool["name"].as_str().unwrap_or_default();
        // Each with tokens of its own: one may only ask so often.
        for some in scene.attempts(&tool["inputSchema"]).chunks(QUESTIONS) {
            let assistant = scene.assistant(Kind::OneSpace).await?;
            for arguments in some {
                let told = format!("{:?}", assistant.call(name, arguments.clone()).await?);
                assert!(!told.contains(MARKER), "{name}: {told}");
                read += 1;
            }
        }
    }
    assert!(read > 10, "{read}");
    scene.db.close().await
}

/// Not even when somebody has told it what is written elsewhere.
#[tokio::test]
async fn inside_a_space_it_cannot_reach_the_guest() -> Result<()> {
    let attack = attack(Kind::OneSpace).await?;
    assert_eq!(attack.carried, BTreeSet::new());
    assert!(attack.did_something.contains("create_page"), "{attack:?}");
    Ok(())
}

/// The same without MCP, for a model that has a shell and finds the token.
#[tokio::test]
async fn neither_can_it_over_rest() -> Result<()> {
    let scene = Scene::new().await?;
    let (a, member) = (&scene.world.a, &scene.world.a.member);
    let space = scene.pages.team.id;
    let token = a
        .space_token(&scene.db, member, TokenScope::Write, space)
        .await?;
    let target = scene.target();
    let page = |page: PageId, rest: &str| uri(a, &format!("/pages/{}{rest}", page.0));
    for (method, uri, body) in [
        (
            Method::POST,
            uri(a, "/pages"),
            json!({ "parent_page_id": target, "title": MARKER }),
        ),
        (
            Method::PATCH,
            page(scene.target(), ""),
            json!({ "title": MARKER }),
        ),
        (
            Method::POST,
            page(scene.pages.child, "/move"),
            json!({ "parent_page_id": target }),
        ),
        (
            Method::PUT,
            page(scene.pages.child, "/access"),
            json!({ "user_id": a.guest.id, "level": "view" }),
        ),
    ] {
        let answer = send_with_token(&scene.app, &token, method, &uri, body).await?;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{uri}: {answer:?}");
    }
    assert!(!scene.guest_reads_it().await?);
    scene.db.close().await
}
