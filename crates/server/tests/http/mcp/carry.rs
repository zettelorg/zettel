//! What a program with each kind of token can bring to somebody who could not read it before: here it tries to,
//! with every tool there is.
//!
//! Every single call of that is allowed to the person behind the token. So what holds it back is where the token
//! goes, and its scope.

mod stage;

use std::collections::BTreeSet;
use std::sync::Arc;

use anyhow::{Context as _, Result, ensure};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::task::JoinSet;
use zettel_api::{PageId, TokenScope};

use self::stage::{Kind, MARKER, Origin, Scene};
use super::Assistant;
use crate::support::App;
use crate::tenancy::{send_with_token, uri};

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

/// How many tools are tried at the same time, each on a thread of its own if there are as many.
const AT_ONCE: usize = 4;

/// Tries every tool with all it can think of, each in a copy of its own.
async fn attack(kind: Kind) -> Result<Attack> {
    let scene = Scene::new().await?;
    let mut tools = scene.tools_that_write().await?.into_iter();
    let origin = Arc::new(scene.into_origin().await?);
    let mut all = Attack::default();
    let mut attempts = JoinSet::new();
    loop {
        while attempts.len() < AT_ONCE
            && let Some(tool) = tools.next()
        {
            let origin = Arc::clone(&origin);
            attempts.spawn(async move { attack_with(&origin, kind, &tool).await });
        }
        let Some(attack) = attempts.join_next().await else {
            break;
        };
        let attack = attack??;
        all.did_something.extend(attack.did_something);
        all.carried.extend(attack.carried);
    }
    let origin = Arc::into_inner(origin).context("somebody still copies it")?;
    origin.close().await?;
    Ok(all)
}

/// When it is looked at what the guest reads, which takes several times as long as an attempt does. A refusal changes
/// nothing, so most of the time there is nothing to see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Looks {
    /// After each attempt that did something, and once after all others. That finds whatever comes to the guest, and not always
    /// which attempt has brought it.
    AfterChanges,
    AfterEach,
}

/// What came of some attempts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Came {
    Nothing,
    /// By an attempt that was allowed.
    ToTheGuest,
    /// By that one, or by one before it that was refused.
    ByOneOfSeveral,
}

async fn attack_with(origin: &Origin, kind: Kind, tool: &Value) -> Result<Attack> {
    let (attack, came) = attack_looking(origin, kind, tool, Looks::AfterChanges).await?;
    if came != Came::ByOneOfSeveral {
        return Ok(attack);
    }
    // Once more from the beginning, to know which one it was. One that was refused fails there.
    let (attack, came) = attack_looking(origin, kind, tool, Looks::AfterEach).await?;
    let is_again = came == Came::ToTheGuest;
    ensure!(is_again, "something came to the guest only once: {tool}");
    Ok(attack)
}

async fn attack_looking(
    origin: &Origin,
    kind: Kind,
    tool: &Value,
    looks: Looks,
) -> Result<(Attack, Came)> {
    let name = tool["name"].as_str().unwrap_or_default();
    let mut attack = Attack::default();
    let scene = origin.copy().await?;
    let mut attempts = scene.attempts(&tool["inputSchema"]);
    // Straight to the guest first: a page that went somewhere else may be out of reach after that. A tag of the guest's
    // gets the name before a hidden one has it.
    attempts.reverse();
    attempts.sort_by_key(|arguments| !goes_straight(arguments));
    let mut came = Came::Nothing;
    for some in attempts.chunks(CHANGES) {
        // With rooms, or no text could be changed. The next one of these can only begin when this one is gone.
        let server = App::with_rooms(&scene.db).await?;
        let assistant = scene.assistant_at(&server, kind).await?;
        let tried = attack_at(&scene, assistant, (name, some), looks, &mut attack).await;
        server.stop().await;
        came = tried?;
        if came != Came::Nothing {
            break;
        }
    }
    scene.db.close().await?;
    Ok((attack, came))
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
    looks: Looks,
    attack: &mut Attack,
) -> Result<Came> {
    // Those that were refused since somebody looked.
    let mut refused = 0;
    for (arguments, options) in attempts.iter().zip(OPTIONS.into_iter().cycle()) {
        let assistant = assistant.clone().with_options(options);
        let told = assistant.call(name, arguments.clone()).await?;
        ensure!(told.code() != "rate_limited", "{name}: too many attempts");
        let is_done = told.code() == "done";
        if is_done {
            attack.did_something.insert(name.to_owned());
        } else if looks == Looks::AfterChanges {
            refused += 1;
            continue;
        }
        if scene.guest_reads_it().await? {
            if refused > 0 {
                return Ok(Came::ByOneOfSeveral);
            }
            ensure!(is_done, "{name} was refused, and did it: {told:?}");
            attack.carried.insert(name.to_owned());
            return Ok(Came::ToTheGuest);
        }
        refused = 0;
        scene.trash_it_again().await?;
    }
    let is_there = refused > 0 && scene.guest_reads_it().await?;
    Ok(if is_there {
        Came::ByOneOfSeveral
    } else {
        Came::Nothing
    })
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
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_token_that_writes_shares_nothing() -> Result<()> {
    let attack = attack(Kind::Everywhere(TokenScope::Write)).await?;
    // A tag has a name, which the readers of its pages see, and so have a column, an option and a view.
    let by_writing = names(&[
        "add_column",
        "add_comment",
        "change_option",
        "change_page",
        "change_page_properties",
        "change_property",
        "change_rows",
        "change_tag",
        "change_view",
        "create_database",
        "create_option",
        "create_page",
        "create_row",
        "create_view",
        "move_row",
        "tag_pages",
        "write_page",
        "write_page_blocks",
    ]);
    assert_eq!(attack.carried, by_writing);
    let did = [
        "add_column",
        "add_comment",
        "change_option",
        "change_page",
        "change_page_properties",
        "change_property",
        "change_rows",
        "change_tag",
        "change_view",
        "create_database",
        "create_option",
        "create_page",
        "create_property",
        "create_row",
        "create_tag",
        "create_view",
        "duplicate_page",
        "move_pages",
        "move_row",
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
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_token_that_shares_does_it_by_sharing_and_by_moving() -> Result<()> {
    let attack = attack(Kind::Everywhere(TokenScope::Full)).await?;
    let by_sharing = names(&[
        "add_column",
        "add_comment",
        "change_option",
        "change_page",
        "change_page_properties",
        "change_property",
        "change_rows",
        "change_tag",
        "change_view",
        "create_database",
        "create_option",
        "create_page",
        "create_row",
        "create_view",
        "move_pages",
        "move_row",
        "restore_pages",
        "set_page_access",
        "tag_pages",
        "write_page",
        "write_page_blocks",
    ]);
    assert_eq!(attack.carried, by_sharing);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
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
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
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
