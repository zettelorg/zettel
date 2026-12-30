use zettel_api::{SpaceId, TokenScope};

use super::*;
use crate::definition::listed;
use crate::options::Options;
use crate::testing::{
    FakeApi, LINE, caller, catalog_of_the_api, catalog_once_all_is_built, run, run_with,
};

fn tools() -> Tools {
    Tools::read(&catalog_of_the_api()).unwrap()
}

/// With the tools of the routes that are not built yet.
fn tools_once_built() -> Tools {
    Tools::read(&catalog_once_all_is_built()).unwrap()
}

const LISTS: [Shown; 2] = [Shown::Core, Shown::All];

async fn found(query: &str, caller: &Caller) -> Vec<Value> {
    let query = ("find_tools", json!({ "query": query }));
    let answer = run(&tools(), query, caller, &FakeApi::default()).await;
    answer.unwrap()["tools"].as_array().unwrap().clone()
}

#[tokio::test]
async fn words_find_the_tool_that_does_it() {
    let caller = caller(TokenScope::Admin);
    for (query, expected) in [
        ("who may see this page", "get_page_access"),
        ("who can see a page", "get_page_access"),
        ("share a page with somebody", "set_page_access"),
        ("sharing", "set_page_access"),
        ("get something out of the trash", "restore_page"),
        ("copy a page", "duplicate_page"),
        ("rename a group", "rename_group"),
        ("people in this workspace", "list_members"),
        ("delete a page forever", "delete_page"),
        ("what was changed and by whom", "list_audit"),
        ("how many people read this", "get_page_audience"),
        ("upload a file or image to a page", "upload_file"),
    ] {
        let found = found(query, &caller).await;
        assert!(found.len() <= FOUND);
        let names: Vec<_> = found
            .iter()
            .map(|it| it["name"].as_str().unwrap())
            .collect();
        assert!(
            names[..names.len().min(4)].contains(&expected),
            "{query}: {names:?}"
        );
    }
}

/// What a list shows in short has to be found by its name, with everything.
#[tokio::test]
async fn a_name_finds_that_tool_and_all_that_is_known_about_it() {
    let caller = caller(TokenScope::Admin);
    for tool in tools().all() {
        let entry = found(tool.name(), &caller).await;
        let [entry] = entry.as_slice() else {
            panic!("{}: {entry:?}", tool.name());
        };
        assert_eq!(entry["name"], tool.name());
        assert_eq!(entry["description"], tool.text());
        let schema = Value::Object(tool.schema().as_ref().clone());
        assert_eq!(entry["input_schema"], schema, "{}", tool.name());
    }
    let several = found("`set_page_access`, restrict_page", &caller).await;
    let names: Vec<_> = several.iter().map(|it| &it["name"]).collect();
    assert_eq!(names, ["set_page_access", "restrict_page"]);
}

/// Nobody has to guess the right word: whoever finds nothing reads what there is.
#[tokio::test]
async fn whoever_finds_nothing_reads_the_names_of_what_they_may_use() {
    for (query, scope) in [
        ("", TokenScope::Admin),
        ("Zeppelin", TokenScope::Admin),
        ("Zeppelin", TokenScope::Read),
    ] {
        let caller = caller(scope);
        let query = ("find_tools", json!({ "query": query }));
        let answer = run(&tools(), query, &caller, &FakeApi::default()).await;
        let answer = answer.unwrap();
        assert_eq!(answer["tools"], json!([]));
        assert!(answer["note"].as_str().unwrap().contains("ask again"));
        let areas = answer["names"].as_object().unwrap().values();
        let mut names: Vec<_> = areas.flat_map(|area| area.as_array().unwrap()).collect();
        names.sort_unstable_by_key(|name| name.as_str());
        let tools = tools();
        let usable = tools.all().iter().filter(|tool| tool.is_for(&caller));
        let usable: Vec<_> = usable.map(Tool::name).collect();
        assert_eq!(names, usable);
        assert!(answer.to_string().len() < 4000, "{answer}");
    }
}

/// One entry of what `find_tools` answers.
async fn entry(name: &str, caller: &Caller) -> Value {
    let words = name.replace('_', " ");
    let found = found(&words, caller).await.into_iter();
    let mut found = found.filter(|it| it["name"] == name);
    found.next().unwrap()
}

#[tokio::test]
async fn it_says_how_to_call_each_and_why_one_cannot_be() {
    let admin = caller(TokenScope::Admin);
    let reads = entry("list_members", &admin).await;
    assert_eq!(
        (&reads["effect"], &reads["call"]),
        (
            &json!("read"),
            &json!("with `run_read_tool`: your list does not have it")
        )
    );
    assert_eq!(reads["input_schema"]["type"], "object");
    let changes = entry("duplicate_page", &admin).await;
    assert_eq!(
        changes["call"],
        "with `run_tool`: your list does not have it"
    );
    // What a list has is called by its name and by nothing else, in the usual list as in the one of all.
    let how = "only by its own name, which is in your list";
    for name in ["read_page", "trash_page"] {
        assert_eq!(entry(name, &admin).await["call"], how, "{name}");
    }
    let query = ("find_tools", json!({ "query": "duplicate_page read_page" }));
    let fake = FakeApi::default();
    let told = run_with(Shown::All, &tools(), query, &admin, &fake).await;
    for entry in told.unwrap()["tools"].as_array().unwrap() {
        assert_eq!(entry["call"], how, "{entry}");
    }
    let for_all = entry("rename_group", &admin).await;
    assert!(
        for_all["call"]
            .as_str()
            .unwrap()
            .contains("by its own name")
    );
    let shares = entry("set_page_access", &admin).await;
    assert!(shares["call"].as_str().unwrap().contains("by its own name"));
    assert_eq!(shares["input_schema"]["type"], "object");

    let reader = caller(TokenScope::Read);
    for name in [
        "rename_group",
        "set_page_access",
        "move_page_changing_access",
    ] {
        let entry = entry(name, &reader).await;
        let call = entry["call"].as_str().unwrap();
        assert!(
            call.starts_with("not_with_this_token: it takes a token with the scope"),
            "{call}"
        );
        assert!(entry["input_schema"].is_null());
    }
    let confined = Caller {
        reach: Some(SpaceId::generate()),
        ..caller(TokenScope::Write)
    };
    let call = &entry("list_members", &confined).await["call"];
    assert!(call.as_str().unwrap().contains("one space"), "{call}");
}

/// What `find_tools` tells this caller about a tool by its name: whether it is told whole, with its arguments and
/// the tool that runs it. It is told nothing else: only that this token cannot, and why.
async fn is_told_whole(tools: &Tools, tool: &Tool, caller: &Caller, shown: Shown) -> bool {
    let query = ("find_tools", json!({ "query": tool.name() }));
    let found = run_with(shown, tools, query, caller, &FakeApi::default()).await;
    let found = found.unwrap()["tools"].take();
    let [entry] = found.as_array().unwrap().as_slice() else {
        panic!("{}: {found:?}", tool.name());
    };
    let call = entry["call"].as_str().unwrap();
    if entry["input_schema"].is_null() {
        assert!(call.starts_with("not_with_this_token: "), "{call}");
        return false;
    }
    let runner = match tool.effect() {
        Effect::Read => "with `run_read_tool`: ",
        Effect::Add | Effect::Change => "with `run_tool`: ",
        Effect::Share | Effect::Destroy => panic!("{} is run by nothing", tool.name()),
    };
    assert!(call.starts_with(runner), "{}: {call}", tool.name());
    assert_eq!(entry["input_schema"]["type"], "object");
    true
}

/// A tool that a list does not have is known through `find_tools` alone. Whoever may run it reads its arguments
/// and which tool runs it. Whoever may not reads that this token cannot, and why, and no argument of it.
#[tokio::test]
async fn a_tool_that_a_list_lacks_is_told_whole_only_to_whoever_may_run_it() {
    let tools = tools_once_built();
    let confined = Caller {
        reach: Some(SpaceId::generate()),
        ..caller(TokenScope::Write)
    };
    let callers = TokenScope::ALL.iter().map(|scope| caller(*scope));
    let mut told = 0;
    for (caller, shown) in callers
        .chain([confined])
        .flat_map(|caller| LISTS.map(|shown| (caller.clone(), shown)))
    {
        for tool in tools.all().iter().filter(|tool| !is_listed(tool, shown)) {
            let whole = is_told_whole(&tools, tool, &caller, shown).await;
            assert_eq!(whole, tool.is_for(&caller), "{}", tool.name());
            told += usize::from(whole && shown == Shown::All);
        }
    }
    assert!(told > 40, "{told}");
}

/// Runs `tool` through `with` for a caller with this list, and says what the refusal is.
async fn refusal(with: &str, tool: &str, (tools, shown): (&Tools, Shown)) -> Option<String> {
    let (fake, admin) = (FakeApi::default(), caller(TokenScope::Admin));
    let id = "00000000-0000-7000-8000-000000000001";
    let inner = json!({ "page_id": id, "destination": LINE });
    let arguments = json!({ "name": tool, "arguments": inner });
    let answer = run_with(shown, tools, (with, arguments), &admin, &fake).await;
    let refusal = answer.err().map(|failure| failure.code().to_owned());
    assert_eq!(refusal.is_none(), !fake.got().is_empty(), "{with} {tool}");
    refusal
}

/// What the two that run others answer about one tool, for an admin with the usual list.
#[derive(Debug, PartialEq, Eq)]
enum Run {
    /// Neither runs it.
    Neither,
    /// `run_tool` gets as far as the tool itself, which may want other arguments than these. The other refuses.
    TheOneThatChanges,
    Both,
}

async fn run_in_the_usual_list(tools: &Tools, name: &str) -> Run {
    let by_name = Some("call_by_name".to_owned());
    let core = (tools, Shown::Core);
    let reads = refusal("run_read_tool", name, core).await != by_name;
    let changes = refusal("run_tool", name, core).await != by_name;
    match (reads, changes) {
        (false, false) => Run::Neither,
        (false, true) => Run::TheOneThatChanges,
        (true, true) => Run::Both,
        (true, false) => panic!("{name} is run by the one that only reads, and not by the other"),
    }
}

/// A person who allows one of the two for good has allowed no more than it says: nothing that their list has
/// under its own name, so nothing that shares or deletes for good, and nothing that changes something with a
/// token of more than `write`, but for the two that the usual list leaves out, for which `run_tool` asks each time
/// (`what_only_its_own_name_reaches_asks_a_person`).
#[tokio::test]
async fn neither_runs_what_the_usual_list_has_nor_what_shares_or_deletes() {
    for (tools, expected) in [(tools(), 0), (tools_once_built(), 2)] {
        let (mut grave, mut found) = (0, 0);
        for tool in tools.all() {
            let is_grave = tool.reached() == Reached::ByName;
            let rule = match tool.effect() {
                Effect::Share | Effect::Destroy => Run::Neither,
                Effect::Add | Effect::Change | Effect::Read if is_listed(tool, Shown::Core) => {
                    Run::Neither
                }
                Effect::Add | Effect::Change => Run::TheOneThatChanges,
                Effect::Read => Run::Both,
            };
            let run = run_in_the_usual_list(&tools, tool.name()).await;
            assert_eq!(run, rule, "{}", tool.name());
            grave += usize::from(is_grave && run == Run::Neither);
            found += usize::from(is_grave && run != Run::Neither);
        }
        assert!(grave > 10, "{grave}");
        assert_eq!(found, expected, "one more of these is a decision");
        let core = (&tools, Shown::Core);
        // "Ask each time" for the trash holds, whatever was allowed for `run_tool`.
        let by_name = Some("call_by_name".to_owned());
        for listed in ["trash_page", "write_page", "read_page"] {
            assert_eq!(refusal("run_tool", listed, core).await, by_name, "{listed}");
        }
        // Nor do they run each other, to any depth.
        for finder in [
            "run_tool",
            "run_read_tool",
            "find_tools",
            "delete_everything",
        ] {
            let refused = refusal("run_tool", finder, core).await;
            assert_eq!(refused.as_deref(), Some("bad_request"), "{finder}");
        }
    }
    let built = tools_once_built();
    let turned = refusal("run_tool", "change_page_to_database", (&built, Shown::Core));
    assert_eq!(turned.await, None);
}

/// Whoever has a tool under its own name has allowed it by that name, or not. So a tool that runs others runs
/// none of the list that it is offered in: an "always" for it covers only what that list does not have. With the
/// list of all that is nothing, until an area is in no list.
#[tokio::test]
async fn a_runner_runs_only_what_its_list_lacks() {
    for (tools, is_built) in [(tools(), false), (tools_once_built(), true)] {
        for (shown, at_least) in [(Shown::Core, 30), (Shown::All, 60)] {
            let (in_the_list, run) = listed_and_run(&tools, shown).await;
            assert!(in_the_list > at_least, "{in_the_list}");
            assert_eq!(run > 0, is_built || shown == Shown::Core, "{run}");
        }
    }
}

/// How many tools an admin has in this list, each of which both runners refuse, and how many changes the list
/// lacks, each of which `run_tool` gets through to.
async fn listed_and_run(tools: &Tools, shown: Shown) -> (usize, usize) {
    let by_name = Some("call_by_name".to_owned());
    let list = listed(tools, &caller(TokenScope::Admin), Options { tools: shown });
    let list: Vec<&str> = list.iter().map(|it| it.name.as_ref()).collect();
    let (has, lacks): (Vec<&Tool>, Vec<&Tool>) =
        (tools.all().iter()).partition(|tool| list.contains(&tool.name()));
    for tool in &has {
        for with in ["run_tool", "run_read_tool"] {
            let refused = refusal(with, tool.name(), (tools, shown)).await;
            assert_eq!(refused, by_name, "{with} {}", tool.name());
        }
    }
    let changes = lacks.iter().filter(|tool| tool.effect() != Effect::Read);
    let changes: Vec<_> = changes.collect();
    for tool in &changes {
        let refused = refusal("run_tool", tool.name(), (tools, shown)).await;
        assert_ne!(refused, by_name, "{}", tool.name());
    }
    (has.len(), changes.len())
}

/// What is found and run is the same call as under its own name: nothing is changed without the line that the
/// server says, whichever way the tool was reached, and with it the same request is made.
#[tokio::test]
async fn a_tool_that_is_run_by_another_asks_for_its_line_as_under_its_own_name() {
    let (tools, caller) = (tools_once_built(), caller(TokenScope::Admin));
    let id = "00000000-0000-7000-8000-000000000001";
    // One that the list of all has in short, and one that takes full access and that the usual list leaves out.
    for (name, body) in [
        ("restore_page", json!({ "to": "original" })),
        ("change_page_to_database", Value::Null),
    ] {
        let tool = tools.find(name).unwrap();
        for line in [None, Some("Read by everybody"), Some(LINE)] {
            let mut arguments = json!({ "page_id": id });
            if !body.is_null() {
                arguments["body"] = body.clone();
            }
            if let Some(line) = line {
                arguments["destination"] = line.into();
            }
            let by_another = FakeApi::default();
            let outer = json!({ "name": name, "arguments": arguments });
            let told = run(&tools, ("run_tool", outer), &caller, &by_another).await;
            let by_name = FakeApi::default();
            let (request, ()) = axum::http::Request::new(()).into_parts();
            let router = by_name.router();
            let api = Api {
                router: &router,
                caller: &caller,
                outer: &request,
            };
            let Value::Object(arguments) = arguments else {
                panic!("arguments are an object");
            };
            let alone = tool.run(arguments, &api).await;
            let code = |failure: &Failure| failure.code().to_owned();
            let (told, alone) = (
                told.err().as_ref().map(code),
                alone.err().as_ref().map(code),
            );
            assert_eq!(told, alone, "{name} with {line:?}");
            assert_eq!(told.is_none(), line == Some(LINE), "{name} with {line:?}");
            assert_eq!(by_another.got(), by_name.got(), "{name} with {line:?}");
        }
    }
}

#[tokio::test]
async fn both_run_what_they_may_with_its_own_arguments() {
    let (fake, caller) = (FakeApi::default(), caller(TokenScope::Admin));
    let id = "00000000-0000-7000-8000-000000000001";
    let read = json!({ "name": "get_page_access", "arguments": { "page_id": id } });
    run(&tools(), ("run_read_tool", read), &caller, &fake)
        .await
        .unwrap();
    let back = json!({ "page_id": id, "body": { "to": "original" }, "destination": LINE });
    let change = json!({ "name": "restore_page", "arguments": back });
    run(&tools(), ("run_tool", change), &caller, &fake)
        .await
        .unwrap();
    let got = fake.got();
    assert!(got[0].ends_with(&format!("/pages/{id}/access")), "{got:?}");
    assert!(got[1].ends_with(&format!("/pages/{id}/restore")), "{got:?}");
}

#[tokio::test]
async fn wrong_arguments_name_themselves() {
    let caller = caller(TokenScope::Admin);
    for (name, arguments, field) in [
        ("find_tools", json!({}), "query"),
        ("find_tools", json!({ "query": 1 }), "query"),
        (
            "find_tools",
            json!({ "query": "x", "scope": "admin" }),
            "scope",
        ),
        ("find_tools", json!({ "query": "a ".repeat(101) }), "query"),
        ("run_tool", json!({ "name": "create_group" }), "arguments"),
        (
            "run_tool",
            json!({ "name": "create_group", "arguments": "{}" }),
            "arguments",
        ),
        ("run_tool", json!({ "arguments": {} }), "name"),
        (
            "run_tool",
            json!({ "name": "create_group", "arguments": {}, "yes": true }),
            "yes",
        ),
    ] {
        let failure = run(&tools(), (name, arguments), &caller, &FakeApi::default()).await;
        let failure = failure.unwrap_err();
        assert_eq!(
            (failure.code(), failure.field()),
            ("bad_request", Some(field))
        );
    }
}

#[test]
fn nobody_is_offered_a_finder_without_a_use_for_it() {
    let names = |tools: &Tools, scope, shown| {
        let caller = caller(scope);
        let definitions = definitions(tools, &caller, shown);
        definitions
            .map(|it| it.name.into_owned())
            .collect::<Vec<_>>()
    };
    let (now, built) = (tools(), tools_once_built());
    for tools in [&now, &built] {
        let core = Shown::Core;
        assert_eq!(
            names(tools, TokenScope::Read, core),
            ["find_tools", "run_read_tool"]
        );
        assert_eq!(
            names(tools, TokenScope::Write, core),
            ["find_tools", "run_read_tool", "run_tool"]
        );
    }
    // Whatever the routes are that are built: one that runs others is there for what the list lacks.
    for tools in [&now, &built] {
        for (scope, shown) in TokenScope::ALL
            .iter()
            .flat_map(|scope| LISTS.map(|shown| (*scope, shown)))
        {
            let caller = caller(scope);
            let lacking = |tool: &&Tool| tool.is_for(&caller) && !is_listed(tool, shown);
            let lacking: Vec<&Tool> = tools.all().iter().filter(lacking).collect();
            let reads = lacking.iter().any(|tool| tool.effect() == Effect::Read);
            let changes = lacking.iter().any(|tool| tool.effect() != Effect::Read);
            let offered = names(tools, scope, shown);
            assert_eq!(offered.contains(&"run_read_tool".to_owned()), reads);
            assert_eq!(offered.contains(&"run_tool".to_owned()), changes);
        }
    }
    assert_eq!(
        names(&built, TokenScope::Read, Shown::All),
        ["find_tools", "run_read_tool"]
    );
    assert_eq!(
        names(&built, TokenScope::Admin, Shown::All),
        ["find_tools", "run_read_tool", "run_tool"]
    );
}
