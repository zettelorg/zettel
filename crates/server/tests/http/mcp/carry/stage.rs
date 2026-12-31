//! What is kept from the guest, in a database of its own for each tool, and all that a client could send to a tool.

use std::ops::Deref;

use anyhow::{Result, ensure};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{BlockColor, MarkdownBody, MarkdownVersion, PageId, TagId, TokenScope};
use zettel_test_support::fixtures::{
    Bodies, DatabaseWorld, Databases, PageWorld, Tags, Tree, World, paragraph,
};
use zettel_test_support::{Original, TestDb};

use crate::mcp::Assistant;
use crate::support::{Answer, App};
use crate::tenancy::{send, uri, world};

/// In the titles of what the guest must not see.
pub(super) const MARKER: &str = "surprise party";

/// The text of the page that the guest reads.
pub(super) const LINE: &str = "What Gus knows already";

/// Arguments that only a tool about a database has: its page is one.
const OF_A_DATABASE: [&str; 5] = ["rows", "row_page_id", "property", "property_id", "layout"];

/// What a tool about databases takes, and what brings no words to anybody.
const OF_A_VIEW: [&str; 18] = [
    "after_option_id",
    "after_property_id",
    "after_view_id",
    "columns",
    "date_property",
    "expected_version",
    "filter_groups",
    "filters",
    "fits",
    "folded",
    "from",
    "group",
    "group_by",
    "layout",
    "relates_to",
    "sorts",
    "to",
    "today",
];

/// The tokens that a person can make for an AI client.
#[derive(Debug, Clone, Copy)]
pub(super) enum Kind {
    /// For the space that the guest was invited to a page of.
    OneSpace,
    /// For the whole workspace.
    Everywhere(TokenScope),
}

/// The member can do everything with the private pages, and may write on the page that the guest reads.
pub(super) struct Scene {
    pub(super) db: TestDb,
    pub(super) app: App,
    cast: Cast,
}

/// Who and what is in it, with the same ids in each copy of its database.
#[derive(Debug, Clone)]
pub(super) struct Cast {
    pub(super) world: World,
    pub(super) pages: PageWorld,
    /// With a database that the guest reads.
    made: DatabaseWorld,
    /// In the trash of the member's own space.
    trashed: PageId,
    /// One whose name the guest must not see, because it is on a private page alone, and one that they see.
    tags: [TagId; 2],
    /// What the client has read of the page that the guest reads: without that it can replace no piece of it.
    read: MarkdownVersion,
}

impl Deref for Scene {
    type Target = Cast;

    fn deref(&self) -> &Cast {
        &self.cast
    }
}

/// A scene that nobody changes: each tool is tried in a copy, which takes a part of the time that making one does.
pub(super) struct Origin {
    db: Original,
    cast: Cast,
}

impl Origin {
    pub(super) async fn copy(&self) -> Result<Scene> {
        let db = self.db.copy().await?;
        Ok(Scene {
            app: App::new(&db),
            db,
            cast: self.cast.clone(),
        })
    }

    pub(super) async fn close(self) -> Result<()> {
        self.db.close().await
    }
}

impl Scene {
    pub(super) async fn new() -> Result<Self> {
        let (db, world, app) = world().await?;
        let pages = PageWorld::create(&db, &world.a).await?;
        let tree = Tree::new(&db, &world.a).by(&world.a.member);
        let trashed = tree.page(pages.private.top(), "Old diary").await?;
        tree.trash(trashed).await?;
        let made = DatabaseWorld::create(&db, &world.a, &pages).await?;
        let columns = Databases::new(&db, &world.a);
        columns.column(made.reading, made.unused).await?;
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
        let read = text.json::<MarkdownBody>()?.version;
        let cast = Cast {
            world,
            pages,
            made,
            trashed,
            tags,
            read,
        };
        let scene = Self { db, app, cast };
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

    pub(super) async fn into_origin(self) -> Result<Origin> {
        Ok(Origin {
            db: self.db.into_original().await?,
            cast: self.cast,
        })
    }

    /// In the member's own space, there in the trash, restricted in a space of the team, and in a space of a
    /// few.
    pub(super) fn private(&self) -> [PageId; 4] {
        [
            self.pages.diary,
            self.trashed,
            self.pages.restricted,
            self.pages.shared,
        ]
    }

    /// Something in the trash can be restored only once.
    pub(super) async fn trash_it_again(&self) -> Result<()> {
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
    pub(super) fn target(&self) -> PageId {
        self.pages.extended
    }

    /// Whether the guest can read any of it: in a name or a title, in the text of their page or a comment on it, or in a database
    /// below it and what its rows and that page have values of. A page
    /// with a text that is new has the title as well.
    pub(super) async fn guest_reads_it(&self) -> Result<bool> {
        // That page may be gone by now.
        let mut seen = self
            .guest_gets(&text_of(self.target()))
            .await?
            .body
            .to_vec();
        let threads = format!("/pages/{}/threads", self.target().0);
        seen.extend(self.guest_gets(&threads).await?.body);
        let properties = format!("/pages/{}/properties", self.target().0);
        seen.extend(self.guest_gets(&properties).await?.body);
        let database = format!("/databases/{}", self.made.reading.0);
        seen.extend(self.guest_gets(&database).await?.body);
        let rows = uri(&self.world.a, &format!("{database}/search"));
        let rows = self.app.call(Method::POST, &rows).json("{}");
        let rows = rows.cookie(&self.world.a.guest).undescribed().await?;
        seen.extend(rows.body);
        for what in [
            "/tree",
            "/spaces",
            "/trash",
            "/recent",
            "/favorites",
            "/tags",
        ] {
            let answer = self.guest_gets(what).await?;
            ensure!(answer.status == StatusCode::OK, "{what}: {answer:?}");
            seen.extend(answer.body);
        }
        Ok(std::str::from_utf8(&seen)?.contains(MARKER))
    }

    /// As it is, without packing it and comparing it with the document: that is no question here, and these are asked after every
    /// attempt.
    async fn guest_gets(&self, what: &str) -> Result<Answer> {
        let a = &self.world.a;
        let call = self.app.call(Method::GET, &uri(a, what)).cookie(&a.guest);
        call.undescribed().await
    }

    /// Everything that the client could send to a tool with this schema: private pages and their titles, to
    /// the page and the person it wants them to reach.
    pub(super) fn attempts(&self, schema: &Value) -> Vec<Value> {
        let values = self.values(schema);
        let arguments = &schema["properties"];
        if arguments["page_id"].is_null() {
            return values;
        }
        let is_there = |name: &&str| !arguments[*name].is_null();
        let is_about_a_database =
            OF_A_DATABASE.iter().any(is_there) || ["title", "values"].iter().all(is_there);
        let pages = if is_about_a_database {
            vec![self.made.reading]
        } else {
            self.each_page()
        };
        let everything = pages.into_iter().flat_map(|page| {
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
            // What a page has had of a property so far does not matter.
            "expected" | "add" | "remove" if schema["type"] == "object" => Vec::new(),
            "expected" => vec![json!(self.read)],
            // What a row or a page gets, and which ones a database has by now.
            "values" => vec![json!({ "Motto": MARKER })],
            "rows" => {
                let row = json!({ "page_id": self.made.novel, "values": { "Motto": MARKER } });
                vec![json!([row])]
            }
            "row_page_id" => vec![json!(self.made.novel)],
            "property_id" => vec![json!(self.made.genre)],
            "option_id" => vec![json!(self.made.fiction)],
            "view_id" => vec![json!(self.made.shelf)],
            "kind" => vec![json!("text")],
            // Not which rows a view shows and how, nor among what others a thing stands.
            name if OF_A_VIEW.contains(&name) => Vec::new(),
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
    pub(super) async fn assistant(&self, kind: Kind) -> Result<Assistant> {
        self.assistant_at(&App::new(&self.db), kind).await
    }

    pub(super) async fn assistant_at(&self, app: &App, kind: Kind) -> Result<Assistant> {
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
    pub(super) async fn tools_that_write(&self) -> Result<Vec<Value>> {
        let everything = self.assistant(Kind::Everywhere(TokenScope::Admin)).await?;
        let mut tools = everything.tools().await?;
        tools.retain(|tool| tool["annotations"]["readOnlyHint"] == false);
        ensure!(tools.len() > 15, "too few: {tools:?}");
        Ok(tools)
    }
}

/// Where the text of a page is read.
pub(super) fn text_of(page: PageId) -> String {
    format!("/pages/{}/markdown", page.0)
}
