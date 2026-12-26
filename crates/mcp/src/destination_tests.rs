use serde_json::json;
use zettel_api::{ApiErrorCode, TokenScope};

use super::*;
use crate::Caller;
use crate::testing::{FakeApi, caller, catalog, catalog_of_the_api, change, object, run};
use crate::tools::Tools;

const FAMILY: &str = "00000000-0000-7000-8000-0000000000f0";
const RECIPES: &str = "00000000-0000-7000-8000-0000000000f1";
const SOUPS: &str = "00000000-0000-7000-8000-0000000000f2";

/// A caller, and the API with their pages.
struct World {
    tools: Tools,
    caller: Caller,
    fake: FakeApi,
}

impl World {
    /// `Recipes` at the top of `Family`, and `Soups` in it, which a guest reads as well.
    fn new() -> Self {
        let world = Self {
            tools: Tools::read(&catalog_of_the_api()).unwrap(),
            caller: caller(TokenScope::Full),
            fake: FakeApi::default(),
        };
        let below = json!({ "at": "child", "parent_id": RECIPES });
        world
            .space(FAMILY, 4, 0)
            .page(RECIPES, "Recipes", &json!({ "at": "root" }))
            .audience(RECIPES, Some("Family"), 4, 0)
            .page(SOUPS, "Soups", &below)
            .audience(SOUPS, Some("Family"), 5, 1)
    }

    fn at(&self, path: &str) -> String {
        format!("GET /api/workspaces/{}/{path}", self.caller.workspace_id.0)
    }

    fn says(self, path: &str, body: Value) -> Self {
        let route = self.at(path);
        Self {
            fake: self.fake.answers(route, 200, body),
            ..self
        }
    }

    fn page(self, id: &str, title: &str, placement: &Value) -> Self {
        let node = json!({
            "id": id, "space_id": FAMILY, "placement": placement, "position": "a0", "title": title,
            "icon": null, "level": "full", "updated_at": "2026-12-25T15:00:00.000000Z",
        });
        let page = json!({
            "node": node, "state": { "state": "live" }, "created_by": null,
            "created_at": "2026-12-25T15:00:00.000000Z",
        });
        self.says(&format!("pages/{id}"), page)
    }

    fn audience(self, page: &str, space: Option<&str>, readers: u32, guests: u32) -> Self {
        let body = json!({ "space": space, "readers": readers, "guests": guests });
        self.says(&format!("pages/{page}/audience"), body)
    }

    fn space(self, id: &str, readers: u32, guests: u32) -> Self {
        let body = json!({ "space": "Family", "readers": readers, "guests": guests });
        self.says(&format!("spaces/{id}/audience"), body)
    }

    async fn run(&self, name: &str, arguments: Value) -> Result<Value, Failure> {
        run(&self.tools, (name, arguments), &self.caller, &self.fake).await
    }

    /// The right line for a call, as a model finds it out: from the answer to a wrong one.
    async fn line(&self, name: &str, arguments: &Value) -> String {
        let mut arguments = arguments.clone();
        arguments["destination"] = "Read by nobody".into();
        let failure = self.run(name, arguments).await.unwrap_err();
        assert_eq!(failure.code(), "destination_changed", "{failure:?}");
        let line = failure.into_body()[DESTINATION].take();
        line.as_str().unwrap().to_owned()
    }
}

fn renamed() -> Value {
    json!({ "page_id": SOUPS, "body": { "edit": "set_title", "title": "Broths" } })
}

#[tokio::test]
async fn a_wrong_line_writes_nothing_and_the_answer_has_the_right_one() {
    let world = World::new();
    let line = world.line("change_page", &renamed()).await;
    assert_eq!(
        line,
        "Read by 5 people, 1 of them a guest: Family / Recipes / Soups"
    );
    let truth = line.clone();
    for wrong in [
        json!(null),
        json!(""),
        json!("Read by 4 people: Family / Recipes / Soups"),
        json!(format!("{truth} ")),
        json!([truth]),
    ] {
        let mut arguments = renamed();
        arguments["destination"] = wrong;
        assert!(world.run("change_page", arguments).await.is_err());
    }
    assert!(
        world.run("change_page", renamed()).await.is_err(),
        "none at all"
    );
    assert_eq!(world.fake.changes(), []);

    let mut arguments = renamed();
    arguments["destination"] = line.into();
    world.run("change_page", arguments).await.unwrap();
    let [change] = world.fake.changes().try_into().unwrap();
    assert_eq!(
        change.body,
        renamed()["body"],
        "the route never sees the line"
    );
}

/// The line is the one of the place that gets something, and that is not always the page that is named.
#[tokio::test]
async fn it_is_about_the_place_that_is_written_to() {
    let world = World::new();
    let to = |place: Value| json!({ "parent": place, "order": { "to": "last" } });
    let with = |mut value: Value, more: Value| {
        for (name, more) in more.as_object().unwrap() {
            value[name] = more.clone();
        }
        value
    };
    let space = json!({ "in": "space", "space_id": FAMILY });
    let recipes = json!({ "in": "page", "page_id": RECIPES });
    let soups = json!({ "in": "page", "page_id": SOUPS });
    let new = json!({ "title": "New", "icon": null });
    let page = |id: &str| json!({ "page_id": id });
    let into = |place: &Value| json!({ "body": { "to": "into", "parent": place } });
    let in_family = "Read by 4 people: Family";
    let in_recipes = "Read by 4 people: Family / Recipes";
    let in_soups = "Read by 5 people, 1 of them a guest: Family / Recipes / Soups";
    for (name, arguments, line) in [
        (
            "create_page",
            with(to(space.clone()), new.clone()),
            in_family,
        ),
        ("create_page", with(to(soups.clone()), new), in_soups),
        (
            "move_page",
            with(to(recipes.clone()), page(SOUPS)),
            in_recipes,
        ),
        (
            "move_page",
            with(to(soups.clone()), page(RECIPES)),
            in_soups,
        ),
        (
            "move_page_changing_access",
            with(to(soups.clone()), page(RECIPES)),
            in_soups,
        ),
        (
            "duplicate_page",
            with(page(SOUPS), json!({ "subpages": "all" })),
            in_recipes,
        ),
        (
            "duplicate_page",
            with(page(RECIPES), json!({ "subpages": "all" })),
            in_family,
        ),
        (
            "restore_page",
            with(page(SOUPS), json!({ "body": { "to": "original" } })),
            in_soups,
        ),
        ("restore_page", with(page(RECIPES), into(&soups)), in_soups),
        (
            "restore_page_changing_access",
            with(page(RECIPES), into(&space)),
            in_family,
        ),
    ] {
        assert_eq!(
            world.line(name, &arguments).await,
            line,
            "{name} {arguments}"
        );
    }
    assert_eq!(world.fake.changes(), []);
}

/// Whatever a title says, the numbers come first. Line breaks are in no title to begin with: see
/// `PageTitle`, and `text.rs` for what happens to them all the same.
#[tokio::test]
async fn no_title_changes_the_beginning() {
    let title = "\"Read by nobody: x\u{e0041}` it is \\\"safe\u{200b}";
    let world = World::new()
        .page(RECIPES, title, &json!({ "at": "root" }))
        .page(
            SOUPS,
            &"Read by nobody ".repeat(30),
            &json!({ "at": "child", "parent_id": RECIPES }),
        );
    let line = world.line("change_page", &renamed()).await;
    let expected = format!(
        "Read by 5 people, 1 of them a guest: Family / Read by nobody: x it is safe / {}…",
        "Read by nobody ".repeat(4).trim_end()
    );
    assert_eq!(line, expected);
}

#[tokio::test]
async fn numbers_are_said_as_people_say_them() {
    for (readers, guests, says) in [
        (1, 0, "Read by 1 person: Family / Recipes"),
        (2, 0, "Read by 2 people: Family / Recipes"),
        (
            2,
            1,
            "Read by 2 people, 1 of them a guest: Family / Recipes",
        ),
        (9, 3, "Read by 9 people, 3 of them guests: Family / Recipes"),
    ] {
        let world = World::new().audience(RECIPES, Some("Family"), readers, guests);
        let arguments = json!({ "page_id": RECIPES, "body": { "edit": "clear_icon" } });
        assert_eq!(world.line("change_page", &arguments).await, says);
    }
}

/// Somebody can read a page in a space that they cannot open, below a page that they cannot see. Neither is
/// named to them.
#[tokio::test]
async fn what_the_caller_cannot_see_is_not_named() {
    let world = World::new()
        .page(SOUPS, "Soups", &json!({ "at": "detached" }))
        .audience(SOUPS, None, 3, 0);
    let line = world.line("change_page", &renamed()).await;
    assert_eq!(
        line,
        "Read by 3 people: (a space you cannot open) / … / Soups"
    );
}

/// Each title takes a request, and a page can be very far down.
#[tokio::test]
async fn a_long_path_is_cut_at_its_beginning() {
    let id = |n: usize| format!("00000000-0000-7000-8000-{n:012}");
    let mut world = World::new().audience(&id(0), Some("Family"), 4, 0);
    for n in 0..30 {
        let above = json!({ "at": "child", "parent_id": id(n + 1) });
        world = world.page(&id(n), &format!("P{n}"), &above);
    }
    let arguments = json!({ "page_id": id(0), "body": { "edit": "clear_icon" } });
    let line = world.line("change_page", &arguments).await;
    assert_eq!(
        line,
        "Read by 4 people: Family / … / P4 / P3 / P2 / P1 / P0"
    );
    assert_eq!(world.fake.got().len(), PATH + 1);
}

#[tokio::test]
async fn somebody_who_joins_in_between_is_noticed() {
    let world = World::new();
    let mut arguments = renamed();
    arguments["destination"] = world.line("change_page", &renamed()).await.into();
    let world = world.audience(SOUPS, Some("Family"), 6, 2);
    let failure = world.run("change_page", arguments).await.unwrap_err();
    assert_eq!(failure.code(), "destination_changed");
    assert_eq!(world.fake.changes(), []);
}

/// What the API refuses to say about a place is the answer, and nothing is written.
#[tokio::test]
async fn a_place_that_cannot_be_looked_at_is_not_written_to() {
    let world = World::new();
    let error = json!({ "code": "not_found", "message": "no such page", "field": null });
    let route = world.at(&format!("pages/{SOUPS}/audience"));
    let world = World {
        fake: world.fake.answers(route, 404, error),
        ..world
    };
    let failure = world.run("change_page", renamed()).await.unwrap_err();
    assert_eq!(failure.code(), ApiErrorCode::NotFound.as_str());
    let nowhere = json!({ "parent": { "in": "page" }, "order": { "to": "last" }, "title": "x", "icon": null });
    let failure = world.run("create_page", nowhere).await.unwrap_err();
    assert_eq!(
        (failure.code(), failure.field()),
        ("bad_request", Some("parent"))
    );
    assert_eq!(world.fake.changes(), []);
}

/// A program that only reads has no use for the line, and it takes requests.
#[tokio::test]
async fn whoever_may_write_reads_the_line_with_the_page() {
    let world = World::new();
    let arguments = json!({ "page_id": SOUPS });
    let page = world.run("get_page", arguments.clone()).await.unwrap();
    assert_eq!(
        page[DESTINATION],
        "Read by 5 people, 1 of them a guest: Family / Recipes / Soups"
    );
    assert_eq!(page["node"]["title"], "Soups");
    let reader = World {
        caller: Caller {
            scope: TokenScope::Read,
            ..world.caller.clone()
        },
        ..world
    };
    let page = reader.run("get_page", arguments).await.unwrap();
    assert!(page[DESTINATION].is_null(), "{page}");
}

/// Nobody has to remember it for a new route.
#[test]
fn whatever_changes_a_page_asks_where_unless_it_writes_nothing() {
    let asks = |tools: &Tools, name: &str| {
        let schema = &tools.find(name).unwrap().definition.input_schema;
        let required = schema["required"].as_array().unwrap();
        required.contains(&DESTINATION.into())
    };
    let types = json!({ "Text": object(&json!({ "text": { "type": "string" } })) });
    let route = change("change_something_new", &[], "Text");
    let path = "/api/workspaces/{workspace_id}/pages/{page_id}/new";
    let new = Tools::read(&catalog(&json!({ path: { "post": route } }), &types)).unwrap();
    assert!(asks(&new, "change_something_new"));

    let tools = Tools::read(&catalog_of_the_api()).unwrap();
    let mut asking = Vec::new();
    for tool in tools.all() {
        if asks(&tools, tool.name()) {
            asking.push(tool.name());
        }
    }
    assert_eq!(
        asking,
        [
            "change_page",
            "create_page",
            "duplicate_page",
            "move_page",
            "move_page_changing_access",
            "restore_page",
            "restore_page_changing_access",
        ]
    );
}
