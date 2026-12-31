//! Every route of the document that only reads, with every id there is, by everybody.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context as _, Result, bail, ensure};
use axum::http;
use serde_json::{Value, json};
use tokio::runtime::Handle;
use uuid::Uuid;
use zettel_api::ImportItemFilter;
use zettel_db::Db;
use zettel_ops::{Answer as Documented, Body, Effect, Operation, Place};
use zettel_server::{Cpu, Search};
use zettel_test_support::TestDb;

use super::archives;
use super::complete::complete;
use super::facts;
use super::inbox;
use super::known::{Known, has_secret, ids_in, marks};
use super::links;
use super::page_tree;
use super::people::{Caller, Stage};
use super::rows;
use super::said::{self, Thread};
use super::truth::{File, Truth};
use super::visitors;
use crate::described;
use crate::support::{Answer, App};

const WORKSPACE: &str = "/api/workspaces/{workspace_id}";

/// How often each route let somebody read a title or the name of a space, so that a test in which nobody
/// ever read anything fails.
#[derive(Debug, Default)]
pub(super) struct Tally {
    pub(super) answers: usize,
    pub(super) refusals: usize,
    /// The marks in what each route answered, counted.
    pub(super) shown: BTreeMap<String, usize>,
    /// Those that are not written yet.
    pub(super) stubs: BTreeSet<String>,
}

/// One request that changes nothing.
struct Question {
    /// What decides who may know of what is asked about, if it is about one thing.
    about: Option<Uuid>,
    /// Which parameter of the query says that, if one does: each refuses in words of its own.
    named_in: &'static str,
    uri: String,
    body: Value,
}

/// A version of Markdown is as long as a secret, and so is the place where a search goes on. Neither is one.
fn without_long_words(text: &str) -> String {
    let mut text = text.to_owned();
    for name in ["\"version\":\"", "\"next\":\""] {
        if let Some(at) = text.find(name) {
            let start = at + name.len();
            let end = text[start..].find('"').map_or(start, |end| start + end);
            text.replace_range(start..end, "");
        }
    }
    text
}

/// Fails if an answer names something that is not in `known`.
pub(super) fn names_only(known: &Known, answer: &Answer) -> Result<()> {
    names_only_text(known, &whole_texts(answer)?)
}

/// An answer in which each text that a search has cut where something is marked is in one piece.
fn whole_texts(answer: &Answer) -> Result<String> {
    fn whole(value: Value) -> Value {
        match value {
            Value::Array(parts) if parts.iter().any(|part| part["emphasis"].is_string()) => {
                let texts = parts.iter().filter_map(|part| part["text"].as_str());
                texts.collect::<String>().into()
            }
            Value::Array(items) => items.into_iter().map(whole).collect(),
            Value::Object(fields) => {
                let fields = fields.into_iter().map(|(name, value)| (name, whole(value)));
                Value::Object(fields.collect())
            }
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => value,
        }
    }
    Ok(match serde_json::from_slice(&answer.body) {
        Ok(json) => whole(json).to_string(),
        Err(_) => match archives::text(&answer.body)? {
            Some(export) => export,
            // The bytes of a file, or nothing.
            None => std::str::from_utf8(&answer.body)?.to_owned(),
        },
    })
}

pub(super) fn names_only_text(known: &Known, text: &str) -> Result<()> {
    let (marks, ids) = (marks(text), ids_in(text));
    let titles: Vec<_> = marks.difference(&known.marks).collect();
    ensure!(titles.is_empty(), "it has the titles {titles:?}: {text}");
    let ids: Vec<_> = ids.difference(&known.ids).collect();
    ensure!(ids.is_empty(), "it has the ids {ids:?}: {text}");
    Ok(())
}

/// How much one server is asked before another takes its place. It counts what a program asks for, and lets it
/// wait after some hundred requests.
const ONE_SERVER: usize = 300;

/// One reading of everything by one caller.
struct Reading<'a> {
    db: &'a TestDb,
    /// Made for this reading of the database. All callers search in it, each as they may.
    search: &'a Search,
    app: App,
    /// How often this server was asked.
    asked: usize,
    truth: &'a Truth,
    /// What is said about the pages, at this moment.
    threads: &'a [Thread],
    caller: &'a Caller,
    known: Known,
    workspace: Uuid,
    tally: Tally,
}

impl Reading<'_> {
    async fn ask(&mut self, operation: &Operation, question: &Question) -> Result<Answer> {
        let Question { uri, body, .. } = question;
        if self.asked == ONE_SERVER {
            let app = App::with_search(self.db, self.search);
            (self.app, self.asked) = (app, 0);
        }
        self.asked += 1;
        let method: http::Method = operation.method.to_string().parse()?;
        let answer = self.caller.send(&self.app, method, uri, body).await?;
        let refused = answer.status.is_client_error();
        let is_fine = answer.is_stub || !answer.status.is_server_error();
        ensure!(is_fine, "{answer:?}");
        // What a refusal says is the same for everybody, but for a tag that is called by a name that none has: that one
        // lists tags which the caller can see.
        let calls_a_tag = answer
            .error()
            .is_ok_and(|it| it.field.as_deref() == Some("tags"));
        let known = if refused && !calls_a_tag {
            Known::default()
        } else {
            // A search repeats the words that it was asked for.
            self.known.clone().and(Known {
                marks: marks(&body.to_string()),
                ..Known::default()
            })
        };
        names_only(&known, &answer)?;
        let text = whole_texts(&answer)?;
        if self.caller.is_assistant {
            self.truth.names_nobody(&text)?;
        }
        ensure!(
            !has_secret(&without_long_words(&text)),
            "it has a secret: {text}"
        );
        self.tally.answers += 1;
        self.tally.refusals += usize::from(refused);
        let route = self.tally.shown.entry(operation.path.as_str().to_owned());
        *route.or_default() += marks(&text).len();
        Ok(answer)
    }

    /// The addresses of an operation: one for all that its path can name, with the id that decides who may
    /// know of it. `None` for a path without one.
    fn addresses(&self, operation: &Operation) -> Result<Vec<(Option<Uuid>, String)>> {
        let path = operation.path.as_str();
        let path = path.replace("{workspace_id}", &self.workspace.to_string());
        let Some(things) = self.things(&path) else {
            ensure!(!path.contains('{'), "teach this test what {path} takes");
            return Ok(vec![(None, path)]);
        };
        // All its names are about something that is not there.
        let nowhere = Uuid::now_v7();
        let mut nothing = path.clone();
        for name in operation.path.placeholders() {
            nothing = nothing.replace(&format!("{{{name}}}"), &nowhere.to_string());
        }
        let mut addresses = Vec::new();
        for ids in things {
            let mut address = path.clone();
            for (name, id) in &ids {
                address = address.replace(name, &id.to_string());
            }
            ensure!(!address.contains('{'), "teach this test what {path} takes");
            addresses.push((ids.first().map(|(_, id)| *id), address));
        }
        addresses.push((Some(nowhere), nothing));
        Ok(addresses)
    }

    /// Everything that a path can be about, each with the ids that go into it: the first of them decides who
    /// may know of it. `None` for a path that names nothing.
    fn things(&self, path: &str) -> Option<Vec<Vec<(&'static str, Uuid)>>> {
        let truth = self.truth;
        let page = |id: Uuid| ("{page_id}", id);
        Some(if path.contains("{file_id}") {
            let files = truth.files.iter();
            // Also by the address of another page: whoever can open both has to ask the right one.
            let others = truth.pages.iter().cycle().skip(1);
            let named = |at, file: &File| vec![page(at), ("{file_id}", file.id)];
            files
                .zip(others)
                .flat_map(|(file, other)| [named(file.page, file), named(other.id, file)])
                .collect()
        } else if path.contains("{thread_id}") {
            said::addresses(self.threads, &truth.pages)
        } else if path.contains("{version_id}") {
            // One of each page: another one of it says the same to everybody.
            let versions: BTreeMap<_, _> = truth.versions.iter().map(|it| (it.page, it)).collect();
            let named = |at, version| vec![page(at), ("{version_id}", version)];
            // Some also by the address of another page.
            let others = truth.pages.iter().zip(versions.values().rev()).take(3);
            let others = others.map(|(other, it)| named(other.id, it.id));
            let own = versions.values().map(|it| named(it.page, it.id));
            own.chain(others).collect()
        } else if path.contains("{tag_id}") {
            truth
                .tags
                .iter()
                .map(|it| vec![("{tag_id}", it.id)])
                .collect()
        } else if path.contains("{conversation_id}") {
            let talks = truth.talks.iter();
            talks.map(|it| vec![("{conversation_id}", it.id)]).collect()
        } else if path.contains("{import_id}") {
            let imports = truth.imports.iter();
            imports.map(|it| vec![("{import_id}", it.id)]).collect()
        } else if path.contains("{page_id}") {
            truth.pages.iter().map(|it| vec![page(it.id)]).collect()
        } else if path.contains("{space_id}") {
            let spaces = truth.spaces.iter();
            spaces.map(|it| vec![("{space_id}", it.id)]).collect()
        } else {
            return None;
        })
    }

    /// With everything that can be asked for in the query: all pages at once, and the start of a list.
    fn queries(&self, operation: &Operation) -> Result<Vec<String>> {
        let mut queries = Vec::new();
        for parameter in &operation.parameters {
            match (parameter.place, parameter.name.as_str()) {
                (Place::Path, _) => {}
                (Place::Query, "ids") => {
                    let ids: Vec<_> = (self.truth.pages.iter())
                        .map(|page| page.id.to_string())
                        .collect();
                    let parts = ids
                        .chunks(100)
                        .map(|part| format!("?ids={}", part.join(",")));
                    queries.extend(parts);
                }
                (Place::Query, "after") => queries.push(String::new()),
                // How much of a list there is at once changes nothing about what is in it.
                (Place::Query, "limit") => {}
                (Place::Query, "state") if said::lists(operation) => queries.extend(said::states()),
                (Place::Query, "state") if inbox::lists(operation) => {
                    queries.extend(inbox::states());
                }
                (Place::Query, "state") => {
                    let states = ImportItemFilter::ALL.iter();
                    queries.extend(states.map(|state| format!("?state={}", state.as_str())));
                }
                // The state says who may see an item, and this says no more.
                (Place::Query, "warning") => queries.push("?warning=damaged_content".to_owned()),
                (Place::Query, "disposition") => {
                    queries.extend(["", "?disposition=inline"].map(str::to_owned));
                }
                (Place::Query, "format") => {
                    queries.extend(["", "?format=html"].map(str::to_owned));
                }
                // Of its text. Whoever asks for none gets the same of a short page.
                (Place::Query, "part") => queries.push("?part=1".to_owned()),
                // Whether they have read what is there now. Only an answer tells anybody a version, and with one of
                // their own they get nothing else, or a refusal.
                (Place::Query, "expected") => {}
                // With the version before it, or with the page. The one before it is read by itself as well.
                (Place::Query, "with") => queries.push("?with=now".to_owned()),
                // Of a tag. Nobody finds one by its name that they do not know of.
                (Place::Query, "name") => {
                    let names = self
                        .truth
                        .tags
                        .iter()
                        .map(|tag| tag.name.replace(' ', "%20"));
                    queries.push(String::new());
                    queries.extend(names.map(|name| format!("?name={name}")));
                }
                // Of a database, by the address of every database and of every other page.
                (Place::Query, "view") => {
                    let views = self.truth.databases.views.iter().map(|(_, view)| *view);
                    let views = views.chain([Uuid::now_v7()]);
                    queries.extend(views.map(|view| format!("?view={view}")));
                }
                (Place::Query, name) => bail!("teach this test what {name} is"),
            }
        }
        if queries.is_empty() {
            queries.push(String::new());
        }
        Ok(queries)
    }

    /// Everything that can be in the body, each with the id that it is about. The last of these names nothing
    /// that is there.
    fn bodies(&self, operation: &Operation) -> Result<Vec<(Option<Uuid>, Value)>> {
        let schema = match &operation.body {
            Body::None => return Ok(vec![(None, Value::Null)]),
            Body::Json(schema) => schema.name(),
            Body::Bytes => bail!("a file is no question"),
        };
        Ok(match schema {
            "SearchRequest" => self.searches(),
            "RowsRequest" => rows::questions(self.truth, false),
            "CountRequest" => rows::questions(self.truth, true),
            // Only for an admin of the server, who may know which workspaces there are, and not what is in them.
            "SsoRuleEdit" => ["a", "b", "nowhere"]
                .map(|workspace| {
                    let rule = json!({ "gives": "group", "group": "SECRET", "workspace": workspace, "fills": "SECRET" });
                    (None, json!({ "edit": "add", "rule": rule }))
                })
                .into(),
            // Somebody who has no link.
            "InviteTokenInput" => vec![(None, json!({ "token": "0".repeat(64) }))],
            other => bail!("teach this test what is asked with a {other}"),
        })
    }

    /// For everything there is, by its name and by its id.
    fn searches(&self) -> Vec<(Option<Uuid>, Value)> {
        let search = |text: &str, field: &str, named: Value| json!({ "text": text, "typing": "in_progress", field: named, "sort": "best" });
        let truth = self.truth;
        let words = ["", "SECRET", "secret", "SECRE", "SECRTE"].into_iter();
        let titles = truth.pages.iter().map(|page| page.title.as_str());
        let mut searches: Vec<_> = words
            .chain(titles)
            .map(|text| (None, search(text, "tags", json!([]))))
            .collect();
        let people = truth.accounts.iter();
        searches.extend(people.map(|user| (None, search("", "created_by_ids", json!([user])))));
        // Also of a workspace that the caller is not in.
        let tags = truth.tags.iter();
        searches.extend(tags.map(|tag| (None, search("", "tags", json!([tag.name])))));
        let mut about = |id: Uuid, field: &str| {
            searches.push((Some(id), search("", field, json!([id]))));
        };
        for page in &truth.pages {
            about(page.id, "below_page_ids");
        }
        for space in &truth.spaces {
            about(space.id, "space_ids");
        }
        for tag in &truth.tags {
            about(tag.id, "tag_ids");
        }
        about(Uuid::now_v7(), "below_page_ids");
        searches
    }

    /// The first one is about an id that nothing has, if there are any about one.
    fn questions(&self, operation: &Operation) -> Result<Vec<Question>> {
        let bodies = self.bodies(operation)?;
        let queries = if page_tree::is_asked(operation) {
            page_tree::queries(self.truth)
        } else {
            let plain = |text| page_tree::Query {
                about: None,
                named_in: "nothing",
                text,
            };
            self.queries(operation)?.into_iter().map(plain).collect()
        };
        let databases = &self.truth.databases;
        let mut questions = Vec::new();
        for (id, address) in self.addresses(operation)?.into_iter().rev() {
            for query in &queries {
                let page_tree::Query {
                    about,
                    named_in,
                    text,
                } = query;
                let asked = bodies.iter().rev().filter(|(_, body)| {
                    databases.asks(id, text) && databases.asks(id, &body.to_string())
                });
                questions.extend(asked.map(|(named, body)| Question {
                    about: id.or(*named).or(*about),
                    named_in,
                    uri: format!("{address}{text}"),
                    body: body.clone(),
                }));
            }
        }
        Ok(questions)
    }

    async fn read(&mut self, operation: &Operation) -> Result<()> {
        let mut nothing_there = BTreeMap::new();
        for question in self.questions(operation)? {
            let Question {
                about,
                named_in,
                uri,
                body,
            } = &question;
            let answer = self.ask(operation, &question).await;
            let answer =
                answer.with_context(|| format!("{} read {uri} {body}", self.caller.name))?;
            if answer.is_stub {
                // It is not written yet, and says the same to everybody who gets that far.
                let path = operation.path.as_str().to_owned();
                self.tally.stubs.insert(path);
                return Ok(());
            }
            let Some(id) = *about else {
                continue;
            };
            let nothing = nothing_there
                .entry(*named_in)
                .or_insert_with(|| answer.clone());
            if self.truth.hides(self.workspace, self.caller, id) {
                ensure!(
                    (answer.status, &answer.body) == (nothing.status, &nothing.body),
                    "{} can tell {uri} {body} from nothing: {answer:?}",
                    self.caller.name
                );
            } else {
                let reader = (self.truth, self.workspace, self.caller);
                said::all_there(self.threads, reader, id, (operation, uri), &answer)?;
                facts::all_there(reader, id, operation, &answer)?;
            }
        }
        Ok(())
    }
}

impl Tally {
    fn add(&mut self, more: Self) {
        self.answers += more.answers;
        self.refusals += more.refusals;
        for (route, count) in more.shown {
            *self.shown.entry(route).or_default() += count;
        }
        self.stubs.extend(more.stubs);
    }
}

/// How many callers read at the same time, each on a thread of its own.
const AT_ONCE: usize = 8;

/// Runs each of these on a thread of its own and waits for them all. Most of the time goes into working out what
/// an answer may say, so readers that take turns on one thread wait for each other. The test that calls this has
/// a runtime with several threads: it is that one which goes on with what the readers wait for.
fn side_by_side<T: Send>(readings: Vec<impl Future<Output = T> + Send>) -> Vec<T> {
    let runtime = &Handle::current();
    tokio::task::block_in_place(|| {
        std::thread::scope(|threads| {
            let running: Vec<_> = readings
                .into_iter()
                .map(|reading| threads.spawn(move || runtime.block_on(reading)))
                .collect();
            let ended = running.into_iter().map(|reader| reader.join());
            ended
                .map(|read| read.unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
                .collect()
        })
    })
}

/// Reads every route as everybody and fails with everything that is wrong. `workspace` is in every path.
pub(super) async fn everything(
    stage: &Stage,
    workspace: Uuid,
    truth: &Truth,
    tally: &mut Tally,
) -> Result<()> {
    let mut problems = Vec::new();
    let search = Search::in_memory(Db::from_pool(stage.db.pool().clone()), Cpu::default());
    let threads = said::threads(&stage.db).await?;
    let readers: Vec<_> = stage.callers.iter().chain(&stage.assistants).collect();
    for some in readers.chunks(AT_ONCE) {
        let mut readings = Vec::new();
        for caller in some {
            let truth = (truth, threads.as_slice());
            readings.push(read_as((stage, &search), workspace, truth, caller));
        }
        for read in side_by_side(readings) {
            let (counted, found) = read?;
            tally.add(counted);
            problems.extend(found);
        }
    }
    ensure!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
    Ok(())
}

/// What one caller reads, and what is wrong with it.
async fn read_as(
    (stage, search): (&Stage, &Search),
    workspace: Uuid,
    (truth, threads): (&Truth, &[Thread]),
    caller: &Caller,
) -> Result<(Tally, Vec<String>)> {
    let mut problems = Vec::new();
    let mut reading = Reading {
        db: &stage.db,
        search,
        app: App::with_search(&stage.db, search),
        asked: 0,
        truth,
        threads,
        caller,
        known: truth
            .known(caller)
            .and(said::tokens(threads, truth, caller)),
        workspace,
        tally: Tally::default(),
    };
    for operation in described::catalog()?.operations() {
        // A socket has no answer to read here, and what it sends has a test of its own. So have the routes for
        // visitors, who are nobody of those here: see `visitors.rs`. And the address of a link: see `links.rs`.
        let is_read = operation.effect == Effect::Read
            && !operation.path.as_str().starts_with(visitors::ROUTES)
            && !links::shows_address(operation)
            && !matches!(operation.answer, Documented::Socket | Documented::Redirect);
        if is_read && let Err(problem) = reading.read(operation).await {
            problems.push(format!("{}: {problem:#}", operation.path));
        }
    }
    if let Err(problem) = complete(stage, workspace, truth, caller).await {
        problems.push(format!("{}: {problem:#}", caller.name));
    }
    if let Err(problem) = inbox::check(stage, workspace, truth, caller).await {
        problems.push(format!("the inbox of {}: {problem:#}", caller.name));
    }
    Ok((reading.tally, problems))
}

/// Every route that shows names of pages, spaces and what is on them, but for those that are not written yet, to
/// compare with what a [`Tally`] saw.
pub(super) fn routes_with_titles(tally: &Tally) -> Vec<String> {
    let rest = [
        "/assistant/conversations/{conversation_id}",
        "/audit",
        "/databases/{page_id}",
        "/databases/{page_id}/csv",
        "/databases/{page_id}/search",
        "/export",
        "/pages",
        "/pages/{page_id}",
        "/pages/{page_id}/access",
        "/pages/{page_id}/audience",
        "/pages/{page_id}/backlinks",
        "/pages/{page_id}/body",
        "/pages/{page_id}/export",
        "/pages/{page_id}/files",
        "/pages/{page_id}/link-previews",
        "/notifications",
        "/page-tree",
        "/pages/{page_id}/markdown",
        "/pages/{page_id}/properties",
        "/pages/{page_id}/recovery",
        "/pages/{page_id}/threads",
        "/pages/{page_id}/threads/{thread_id}",
        "/properties",
        "/public-links",
        "/pages/{page_id}/versions",
        "/pages/{page_id}/versions/{version_id}",
        "/pages/{page_id}/versions/{version_id}/changes",
        "/pages/{page_id}/versions/{version_id}/markdown",
        "/search",
        "/spaces",
        "/spaces/{space_id}/audience",
        "/spaces/{space_id}/export",
        "/tags",
        "/tags/{tag_id}/pages",
        "/trash",
        "/tree",
    ];
    let routes = rest.into_iter().map(|rest| format!("{WORKSPACE}{rest}"));
    routes
        .filter(|route| !tally.stubs.contains(route))
        .collect()
}
