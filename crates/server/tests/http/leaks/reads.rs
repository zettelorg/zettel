//! Every route of the document that only reads, with every id there is, by everybody.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context as _, Result, bail, ensure};
use axum::http;
use serde_json::{Value, json};
use tokio::runtime::Handle;
use uuid::Uuid;
use zettel_api::ImportItemFilter;
use zettel_db::Db;
use zettel_embed_mock::MockModel;
use zettel_ops::{Answer as Documented, Body, Effect, Operation, Place};
use zettel_server::{Cpu, Meaning, Search};
use zettel_test_support::until;

use super::complete::complete;
use super::facts;
use super::inbox;
use super::known::{Known, has_secret, marks, names_only_text, whole_texts, without_long_words};
use super::links;
use super::page_tree;
use super::people::{Caller, Readers, Stage};
use super::rows;
use super::said::{self, Thread};
use super::searched;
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
    /// How many pages a search has found by what they mean.
    pub(super) similar: usize,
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

/// How much one server is asked by a program before another takes its place. It counts what a program asks for, and lets it
/// wait after some hundred requests. To make one takes as long as fifty of them.
const ONE_SERVER: usize = 300;

/// One reading of everything by one caller.
struct Reading<'a> {
    db: &'a Db,
    /// Made for this reading of the database. All callers search in it, each as they may.
    search: &'a Search,
    meaning: &'a Meaning,
    app: App,
    /// How often this server was asked.
    asked: usize,
    truth: &'a Truth,
    /// The things that are asked about: all of them, or some.
    about: &'a Truth,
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
        if self.asked == ONE_SERVER && self.caller.token().is_some() {
            let app = App::with_search(self.db, self.search, self.meaning);
            (self.app, self.asked) = (app, 0);
        }
        self.asked += 1;
        let method: http::Method = operation.method.to_string().parse()?;
        let answer = self.caller.send(&self.app, method, uri, body).await?;
        let refused = answer.status.is_client_error();
        let is_fine = answer.is_stub || !answer.status.is_server_error();
        ensure!(is_fine, "{answer:?}");
        // What a refusal says is the same for everybody, but for a tag or a heading that is called by words that none has:
        // that one lists those which the caller can see.
        let field = answer.error().ok().and_then(|it| it.field);
        let lists_names = matches!(field.as_deref(), Some("tags" | "heading"));
        // A search repeats the words that it was asked for.
        let repeated = Known {
            marks: marks(&body.to_string()),
            ..Known::default()
        };
        let known: &[&Known] = if refused && !lists_names {
            &[]
        } else {
            &[&self.known, &repeated]
        };
        let text = whole_texts(&answer)?;
        let named = names_only_text(known, &text)?;
        if self.caller.is_assistant {
            self.truth.names_nobody(&text)?;
        }
        ensure!(
            !has_secret(&without_long_words(&text)),
            "it has a secret: {text}"
        );
        self.tally.answers += 1;
        self.tally.refusals += usize::from(refused);
        self.tally.similar += text.matches("by_meaning").count();
        let route = self.tally.shown.entry(operation.path.as_str().to_owned());
        *route.or_default() += named.len();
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
        let truth = self.about;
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
            let of_these = |it: &&Thread| truth.pages.iter().any(|page| page.id == it.page);
            let threads = self.threads.iter().filter(of_these).cloned();
            said::addresses(&threads.collect::<Vec<_>>(), &truth.pages)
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
        } else if path.contains("{turn_id}") {
            let talks = truth.talks.iter();
            let turns = talks.flat_map(|it| it.turns.iter().map(|turn| (it.id, *turn)));
            let named = |(talk, turn)| vec![("{conversation_id}", talk), ("{turn_id}", turn)];
            turns.map(named).collect()
        } else if path.contains("{property_id}") {
            let all = truth.properties.properties.iter();
            all.map(|it| vec![("{property_id}", it.id)]).collect()
        } else if path.contains("{conversation_id}") {
            let talks = truth.talks.iter();
            talks.map(|it| vec![("{conversation_id}", it.id)]).collect()
        } else if path.contains("{import_id}") {
            let imports = truth.imports.iter();
            imports.map(|it| vec![("{import_id}", it.id)]).collect()
        } else if path.contains("{help_id}") {
            // Help with a text is what its person has sent, changed: nobody else gets it, which `assistant/texts.rs` tries.
            // Here nobody has asked for any, whichever page it is.
            let help = ("{help_id}", Uuid::now_v7());
            let some = truth.pages.iter().take(3);
            some.map(|it| vec![page(it.id), help]).collect()
        } else if path.contains("{page_id}") {
            truth.pages.iter().map(|it| vec![page(it.id)]).collect()
        } else if path.contains("{space_id}") {
            let spaces = truth.spaces.iter();
            spaces.map(|it| vec![("{space_id}", it.id)]).collect()
        } else if path.contains("{user_id}") {
            // Only for an admin of the server, who may know of every account.
            let some = truth.accounts.iter().take(3);
            some.map(|id| vec![("{user_id}", *id)]).collect()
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
                    let ids: Vec<_> = (self.about.pages.iter())
                        .map(|page| page.id.to_string())
                        .collect();
                    let parts = ids
                        .chunks(100)
                        .map(|part| format!("?ids={}", part.join(",")));
                    queries.extend(parts);
                }
                (Place::Query, "after") => queries.push(String::new()),
                // Which state of a question they have. One that has ended is told at once, whatever it is.
                (Place::Query, "seen") => queries.push("?seen=1".to_owned()),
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
                // Of its text as well. Whoever cannot open the page must not learn whether it has such a heading.
                (Place::Query, "heading") => queries.push("?heading=TEXT".to_owned()),
                // Whether they have read what is there now. Only an answer tells anybody a version, and with one of
                // their own they get nothing else, or a refusal.
                (Place::Query, "expected") => {}
                // With the version before it, or with the page. The one before it is read by itself as well.
                (Place::Query, "with") => queries.push("?with=now".to_owned()),
                // Of a tag. Nobody finds one by its name that they do not know of.
                (Place::Query, "name") => {
                    let names = self
                        .about
                        .tags
                        .iter()
                        .map(|tag| tag.name.replace(' ', "%20"));
                    queries.push(String::new());
                    queries.extend(names.map(|name| format!("?name={name}")));
                }
                // Of a database, by the address of every database and of every other page.
                (Place::Query, "view_id") => {
                    let views = self.about.databases.views.iter().map(|(_, view)| *view);
                    let views = views.chain([Uuid::now_v7()]);
                    queries.extend(views.map(|view| format!("?view_id={view}")));
                }
                // It says which rows are in the file, and nothing about anybody.
                (Place::Query, "today") => queries.push("?today=2026-05-01".to_owned()),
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
            "SearchRequest" => searched::questions(self.about),
            "SearchRows" => rows::questions(self.about),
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

    /// The first one is about an id that nothing has, if there are any about one.
    fn questions(&self, operation: &Operation) -> Result<Vec<Question>> {
        let bodies = self.bodies(operation)?;
        let queries = if page_tree::is_asked(operation) {
            page_tree::queries(self.about)
        } else {
            let plain = |text| page_tree::Query {
                about: None,
                named_in: "nothing",
                text,
            };
            self.queries(operation)?.into_iter().map(plain).collect()
        };
        let databases = &self.about.databases;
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
        self.similar += more.similar;
        for (route, count) in more.shown {
            *self.shown.entry(route).or_default() += count;
        }
        self.stubs.extend(more.stubs);
    }
}

/// How many callers read at the same time, each on a thread of its own. Two thirds of the time they wait for Postgres.
const AT_ONCE: usize = 12;

/// Runs these on [`AT_ONCE`] threads, each of which takes the next one when it is done with one, and waits for them all.
/// The other third goes into working out what an answer may say, so readers that take turns on one thread wait for each
/// other. The test that calls this has a runtime with several threads: it is that one which goes on with what the
/// readers wait for.
fn side_by_side<T: Send>(readings: Vec<impl Future<Output = T> + Send>) -> Vec<T> {
    let runtime = &Handle::current();
    let next = &Mutex::new(readings.into_iter());
    let take = || next.lock().unwrap_or_else(PoisonError::into_inner).next();
    let read = || std::iter::from_fn(take).map(|reading| runtime.block_on(reading));
    tokio::task::block_in_place(|| {
        std::thread::scope(|threads| {
            let running: Vec<_> = (0..AT_ONCE)
                .map(|_| threads.spawn(move || read().collect::<Vec<_>>()))
                .collect();
            let ended = running.into_iter().map(|reader| reader.join());
            ended
                .flat_map(|read| read.unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
                .collect()
        })
    })
}

/// Reads every route about all that there is: see [`everything_about`].
pub(super) async fn everything(
    asked: (&Stage, Readers),
    workspace: Uuid,
    truth: &Truth,
    tally: &mut Tally,
) -> Result<()> {
    everything_about(truth, asked, workspace, truth, tally).await
}

/// Reads every route about the things of `about`, which are some of those in `truth`, as each of these, and fails with
/// everything that is wrong. `workspace` is in every path.
pub(super) async fn everything_about(
    about: &Truth,
    (stage, readers): (&Stage, Readers),
    workspace: Uuid,
    truth: &Truth,
    tally: &mut Tally,
) -> Result<()> {
    let mut problems = Vec::new();
    // With as many connections as a server has: those of the test are fewer than its readers.
    let db = zettel_db::connect_to_change(&stage.db.url()).await?;
    let search = Search::in_memory(db.clone(), Cpu::default());
    // To it all secrets mean the same, so whoever searches for one is near to all of them.
    let model = MockModel::new().same(&["SECRET", "ROOM", "TEXT"]);
    let meaning = Meaning::for_tests(db.clone(), Cpu::default(), Arc::new(model));
    // A runtime of several threads goes on with the reading meanwhile.
    tokio::task::block_in_place(|| {
        let settled = async || Ok(meaning.is_settled());
        Handle::current().block_on(until("the model has read everything", settled))
    })?;
    let threads = said::threads(&stage.db).await?;
    let readings = stage.readers(readers).map(|caller| {
        let truth = (truth, about, threads.as_slice());
        read_as((stage, &db, &search, &meaning), workspace, truth, caller)
    });
    for read in side_by_side(readings.collect()) {
        let (counted, found) = read?;
        tally.add(counted);
        problems.extend(found);
    }
    meaning.stop().await;
    db.close().await;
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
    (stage, db, search, meaning): (&Stage, &Db, &Search, &Meaning),
    workspace: Uuid,
    (truth, about, threads): (&Truth, &Truth, &[Thread]),
    caller: &Caller,
) -> Result<(Tally, Vec<String>)> {
    let mut problems = Vec::new();
    let mut reading = Reading {
        db,
        search,
        meaning,
        app: App::with_search(db, search, meaning),
        asked: 0,
        truth,
        about,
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
    if let Err(problem) = searched::check(stage, workspace, truth, caller).await {
        problems.push(format!("what {} searches for: {problem:#}", caller.name));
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
        "/assistant/conversations/{conversation_id}/turns/{turn_id}",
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
        "/properties/{property_id}",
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
