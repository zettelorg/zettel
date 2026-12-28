//! Every route of the document that only reads, with every id there is, by everybody.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context as _, Result, bail, ensure};
use axum::http;
use futures_util::future::try_join_all;
use serde_json::{Value, json};
use uuid::Uuid;
use zettel_api::ImportItemFilter;
use zettel_db::Db;
use zettel_ops::{Answer as Documented, Body, Effect, Operation, Place};
use zettel_server::{Cpu, Search};
use zettel_test_support::TestDb;

use super::archives;
use super::known::{Known, marks};
use super::people::{Caller, Stage};
use super::truth::{File, Truth, VIEW};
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
    uri: String,
    body: Value,
}

/// Every id in a text, whatever is around it.
pub(super) fn ids_in(text: &str) -> BTreeSet<Uuid> {
    const LENGTH: usize = 36;
    let is_id = |start: usize| text.get(start..start + LENGTH);
    (0..text.len())
        .filter_map(is_id)
        .filter(|word| word.as_bytes().get(8) == Some(&b'-'))
        .filter_map(|word| Uuid::try_parse(word).ok())
        .collect()
}

/// Whether there is something like the secret of a link, a session or a token in a text.
fn has_secret(text: &str) -> bool {
    let is_digit = |byte: &u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte);
    text.as_bytes()
        .windows(64)
        .any(|word| word.iter().all(is_digit))
}

/// A version of Markdown is as long as a secret, and is none.
pub(super) fn without_version(text: &str) -> String {
    const VERSION: &str = "\"version\":\"";
    let mut text = text.to_owned();
    if let Some(at) = text.find(VERSION) {
        let start = at + VERSION.len();
        let end = text[start..].find('"').map_or(start, |end| start + end);
        text.replace_range(start..end, "");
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
        // What a refusal says is the same for everybody.
        let known = if refused {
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
        ensure!(
            !has_secret(&without_version(&text)),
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
                (Place::Query, "before" | "after") => queries.push(String::new()),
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
            // Somebody who has no link.
            "InviteTokenInput" => vec![(None, json!({ "token": "0".repeat(64) }))],
            other => bail!("teach this test what is asked with a {other}"),
        })
    }

    /// For everything there is, by its name and by its id.
    fn searches(&self) -> Vec<(Option<Uuid>, Value)> {
        let search = |text: &str, filters: Value| json!({ "text": text, "typing": "in_progress", "filters": filters, "sort": "best" });
        let truth = self.truth;
        let words = ["", "SECRET", "secret", "SECRE", "SECRTE"].into_iter();
        let titles = truth.pages.iter().map(|page| page.title.as_str());
        let mut searches: Vec<_> = words
            .chain(titles)
            .map(|text| (None, search(text, json!([]))))
            .collect();
        let people = truth.accounts.iter();
        searches.extend(people.map(|user| {
            let filter = json!([{ "filter": "created_by", "user_id": user }]);
            (None, search("", filter))
        }));
        let mut about = |id: Uuid, kind: &str, field: &str| {
            let filter = json!([{ "filter": kind, field: id }]);
            searches.push((Some(id), search("", filter)));
        };
        for page in &truth.pages {
            about(page.id, "below", "page_id");
        }
        for space in &truth.spaces {
            about(space.id, "space", "space_id");
        }
        for tag in &truth.tags {
            about(tag.id, "tag", "tag_id");
        }
        about(Uuid::now_v7(), "below", "page_id");
        searches
    }

    /// The first one is about an id that nothing has, if there are any about one.
    fn questions(&self, operation: &Operation) -> Result<Vec<Question>> {
        let (queries, bodies) = (self.queries(operation)?, self.bodies(operation)?);
        let mut questions = Vec::new();
        for (id, address) in self.addresses(operation)?.into_iter().rev() {
            for query in &queries {
                questions.extend(bodies.iter().rev().map(|(named, body)| Question {
                    about: id.or(*named),
                    uri: format!("{address}{query}"),
                    body: body.clone(),
                }));
            }
        }
        Ok(questions)
    }

    async fn read(&mut self, operation: &Operation) -> Result<()> {
        let mut nothing_there = None;
        for question in self.questions(operation)? {
            let Question { about, uri, body } = &question;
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
            let nothing = nothing_there.get_or_insert_with(|| answer.clone());
            if self.truth.hides(self.workspace, self.caller, id) {
                ensure!(
                    (answer.status, &answer.body) == (nothing.status, &nothing.body),
                    "{} can tell {uri} {body} from nothing: {answer:?}",
                    self.caller.name
                );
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

/// How many callers read at the same time. The test waits for Postgres most of the time.
const AT_ONCE: usize = 4;

/// Reads every route as everybody and fails with everything that is wrong. `workspace` is in every path.
pub(super) async fn everything(
    stage: &Stage,
    workspace: Uuid,
    truth: &Truth,
    tally: &mut Tally,
) -> Result<()> {
    let mut problems = Vec::new();
    let search = Search::in_memory(Db::from_pool(stage.db.pool().clone()), Cpu::default());
    for some in stage.callers.chunks(AT_ONCE) {
        let mut readings = Vec::new();
        for caller in some {
            readings.push(read_as((stage, &search), workspace, truth, caller));
        }
        for (counted, found) in try_join_all(readings).await? {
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
    truth: &Truth,
    caller: &Caller,
) -> Result<(Tally, Vec<String>)> {
    let mut problems = Vec::new();
    let mut reading = Reading {
        db: &stage.db,
        search,
        app: App::with_search(&stage.db, search),
        asked: 0,
        truth,
        caller,
        known: truth.known(caller),
        workspace,
        tally: Tally::default(),
    };
    for operation in described::catalog()?.operations() {
        // A socket has no answer to read here, and what it sends has a test of its own. So have the routes for
        // visitors, who are nobody of those here: see `visitors.rs`.
        let is_read = operation.effect == Effect::Read
            && !operation.path.as_str().starts_with(visitors::ROUTES)
            && !matches!(operation.answer, Documented::Socket | Documented::Redirect);
        if is_read && let Err(problem) = reading.read(operation).await {
            problems.push(format!("{}: {problem:#}", operation.path));
        }
    }
    if let Err(problem) = complete(stage, workspace, truth, caller).await {
        problems.push(format!("{}: {problem:#}", caller.name));
    }
    Ok((reading.tally, problems))
}

/// The id and the level of everything in a list.
fn levels(items: &Value) -> Result<BTreeMap<Uuid, String>> {
    let items = items.as_array().context("it is not a list")?;
    let entry = |item: &Value| {
        let (id, level) = (item["id"].as_str()?, item["level"].as_str()?);
        Some((Uuid::try_parse(id).ok()?, level.to_owned()))
    };
    let entries = items.iter().map(entry);
    entries.collect::<Option<_>>().context("without a level")
}

fn word(level: i16) -> String {
    let word = match level {
        10 => "view",
        20 => "comment",
        30 => "edit",
        40 => "full",
        _ => "nothing",
    };
    word.to_owned()
}

/// The other side: nothing is missing from the lists that are supposed to have everything, and each thing
/// is there with what the caller may do.
async fn complete(stage: &Stage, workspace: Uuid, truth: &Truth, caller: &Caller) -> Result<()> {
    let is_in = truth.role(workspace, caller.user).is_some()
        && caller.only_with.is_none_or(|only| only == workspace)
        && truth.is_signed_in(caller);
    if !is_in {
        return Ok(());
    }
    let list = async |rest: &str| -> Result<Value> {
        let uri = format!("/api/workspaces/{workspace}{rest}");
        let answer = caller.get(&stage.app, &uri).await?;
        answer.json().context(uri)
    };
    let pages = || truth.pages.iter().filter(|it| it.workspace == workspace);
    let level = |page| truth.on_page(caller, page);
    let live: BTreeMap<_, _> = pages()
        .filter(|page| page.trash_root.is_none() && level(page) >= VIEW)
        .map(|page| (page.id, word(level(page))))
        .collect();
    let tree = list("/tree").await?;
    ensure!(tree["next"].is_null(), "the tree has more parts");
    let tree = levels(&tree["pages"])?;
    ensure!(tree == live, "the tree is {tree:?} and not {live:?}");
    let export = format!("/api/workspaces/{workspace}/export");
    let export = caller.get(&stage.app, &export).await?;
    archives::has_only(&export.body, live.keys().copied().collect())?;

    // The server that has made all changes: its index is behind some of them.
    let search =
        json!({ "text": "SECRET TEXT", "typing": "in_progress", "filters": [], "sort": "best" });
    let uri = format!("/api/workspaces/{workspace}/search");
    let found = caller
        .send(&stage.app, http::Method::POST, &uri, &search)
        .await?;
    names_only(&truth.known(caller), &found).context("behind")?;
    found.json::<Value>()?;

    let hidden_above = |page: &super::truth::Page| {
        let above = page.parent.and_then(|id| truth.page(id));
        above.is_none_or(|above| level(above) == 0)
    };
    let trashed: BTreeMap<_, _> = pages()
        .filter(|page| page.trash_root.is_some() && level(page) >= VIEW)
        .filter(|page| page.trash_root == Some(page.id) || hidden_above(page))
        .map(|page| (page.id, word(level(page))))
        .collect();
    let trash = levels(&list("/trash").await?["pages"])?;
    ensure!(
        trash == trashed,
        "the trash is {trash:?} and not {trashed:?}"
    );

    let mine: BTreeMap<_, _> = (truth.spaces.iter())
        .filter(|space| space.workspace == workspace && truth.on_space(caller, space) >= VIEW)
        .map(|space| (space.id, word(truth.on_space(caller, space))))
        .collect();
    let spaces = levels(&list("/spaces").await?)?;
    ensure!(spaces == mine, "the spaces are {spaces:?} and not {mine:?}");

    // Whoever knows of a tag finds all pages with it that they can read.
    let known: Vec<_> = (truth.tags.iter())
        .filter(|tag| tag.workspace == workspace && truth.knows_tag(caller, tag))
        .collect();
    let tags = ids_in(&list("/tags").await?.to_string());
    let expected: BTreeSet<_> = known.iter().map(|tag| tag.id).collect();
    ensure!(
        tags == expected,
        "the tags are {tags:?} and not {expected:?}"
    );
    for tag in known {
        let found = levels(&list(&format!("/tags/{}/pages", tag.id)).await?["pages"])?;
        let has_it = |(page, _): &(&Uuid, &String)| tag.pages.contains(page);
        let expected = live.iter().filter(has_it);
        let expected: BTreeMap<_, _> = expected.map(|(id, level)| (*id, level.clone())).collect();
        ensure!(
            found == expected,
            "{found:?} have the tag, and not {expected:?}"
        );
    }
    Ok(())
}

/// Every route that shows names of pages, spaces and what is on them, but for those that are not written yet, to
/// compare with what a [`Tally`] saw.
pub(super) fn routes_with_titles(tally: &Tally) -> Vec<String> {
    let rest = [
        "/audit",
        "/export",
        "/pages",
        "/pages/{page_id}",
        "/pages/{page_id}/access",
        "/pages/{page_id}/audience",
        "/pages/{page_id}/backlinks",
        "/pages/{page_id}/body",
        "/pages/{page_id}/export",
        "/pages/{page_id}/files",
        "/pages/{page_id}/markdown",
        "/pages/{page_id}/recovery",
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
