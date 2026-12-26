//! Every GET of the document, with every id there is, by everybody.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context as _, Result, bail, ensure};
use futures_util::future::try_join_all;
use serde_json::Value;
use uuid::Uuid;
use zettel_api::ImportItemFilter;
use zettel_ops::{Answer as Documented, Method, Operation, Place};
use zettel_test_support::TestDb;

use super::people::{Caller, Stage};
use super::truth::{Known, Truth, VIEW, marks};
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

/// Fails if an answer names something that is not in `known`.
pub(super) fn names_only(known: &Known, answer: &Answer) -> Result<()> {
    let text = std::str::from_utf8(&answer.body)?;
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
    app: App,
    /// How often this server was asked.
    asked: usize,
    truth: &'a Truth,
    caller: &'a Caller,
    known: Known,
    workspace: Uuid,
    tally: &'a mut Tally,
}

impl Reading<'_> {
    async fn ask(&mut self, operation: &Operation, uri: &str) -> Result<Answer> {
        if self.asked == ONE_SERVER {
            (self.app, self.asked) = (App::new(self.db), 0);
        }
        self.asked += 1;
        let answer = self.caller.get(&self.app, uri).await?;
        let refused = answer.status.is_client_error();
        let is_fine = answer.is_stub || !answer.status.is_server_error();
        ensure!(is_fine, "{answer:?}");
        // What a refusal says is the same for everybody.
        let nothing = Known::default();
        names_only(if refused { &nothing } else { &self.known }, &answer)?;
        let text = std::str::from_utf8(&answer.body)?;
        ensure!(!has_secret(text), "it has a secret: {text}");
        self.tally.answers += 1;
        self.tally.refusals += usize::from(refused);
        let route = self.tally.shown.entry(operation.path.as_str().to_owned());
        *route.or_default() += marks(text).len();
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
            files
                .map(|file| vec![page(file.page), ("{file_id}", file.id)])
                .collect()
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
                (Place::Query, "disposition") => {
                    queries.extend(["", "?disposition=inline"].map(str::to_owned));
                }
                (Place::Query, name) => bail!("teach this test what {name} is"),
            }
        }
        if queries.is_empty() {
            queries.push(String::new());
        }
        Ok(queries)
    }

    async fn read(&mut self, operation: &Operation) -> Result<()> {
        let mut nothing_there = None;
        for (id, address) in self.addresses(operation)?.into_iter().rev() {
            for query in self.queries(operation)? {
                let uri = format!("{address}{query}");
                let answer = self.ask(operation, &uri).await;
                let answer = answer.with_context(|| format!("{} read {uri}", self.caller.name))?;
                if answer.is_stub {
                    // It is not written yet, and says the same to everybody who gets that far.
                    return Ok(());
                }
                let Some(id) = id else {
                    continue;
                };
                // The first one is an id that nothing has.
                let nothing = nothing_there.get_or_insert_with(|| answer.clone());
                if self.truth.hides(self.workspace, self.caller, id) {
                    ensure!(
                        (answer.status, &answer.body) == (nothing.status, &nothing.body),
                        "{} can tell {uri} from nothing: {answer:?}",
                        self.caller.name
                    );
                }
            }
        }
        Ok(())
    }
}

impl Tally {
    fn add(&mut self, other: Self) {
        self.answers += other.answers;
        self.refusals += other.refusals;
        for (route, count) in other.shown {
            *self.shown.entry(route).or_default() += count;
        }
    }
}

/// How many people read at a time: as many as the database of a test has connections.
const READERS: usize = 4;

/// Reads every route as everybody and fails with everything that is wrong. `workspace` is in every path.
pub(super) async fn everything(
    stage: &Stage,
    workspace: Uuid,
    truth: &Truth,
    tally: &mut Tally,
) -> Result<()> {
    let mut problems = Vec::new();
    for some in stage.callers.chunks(READERS) {
        let mut readers = Vec::new();
        for caller in some {
            readers.push(everything_as(stage, workspace, truth, caller));
        }
        for (read, wrong) in try_join_all(readers).await? {
            tally.add(read);
            problems.extend(wrong);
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

/// What one of them reads, and what is wrong with it.
async fn everything_as(
    stage: &Stage,
    workspace: Uuid,
    truth: &Truth,
    caller: &Caller,
) -> Result<(Tally, Vec<String>)> {
    let (mut tally, mut problems) = (Tally::default(), Vec::new());
    let mut reading = Reading {
        db: &stage.db,
        app: App::new(&stage.db),
        asked: 0,
        truth,
        caller,
        known: truth.known(caller),
        workspace,
        tally: &mut tally,
    };
    for operation in described::catalog()?.operations() {
        // A socket has no answer to read here, and what it sends has a test of its own.
        let is_read = operation.method == Method::Get
            && !matches!(operation.answer, Documented::Socket | Documented::Redirect);
        if is_read && let Err(problem) = reading.read(operation).await {
            problems.push(format!("{}: {problem:#}", operation.path));
        }
    }
    if let Err(problem) = complete(stage, workspace, truth, caller).await {
        problems.push(format!("{}: {problem:#}", caller.name));
    }
    Ok((tally, problems))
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
    Ok(())
}

/// Every route that is about pages and spaces, to compare with what a [`Tally`] saw.
pub(super) fn routes_with_titles() -> Vec<String> {
    let rest = [
        "/audit",
        "/pages",
        "/pages/{page_id}",
        "/pages/{page_id}/access",
        "/pages/{page_id}/audience",
        "/spaces",
        "/spaces/{space_id}/audience",
        "/trash",
        "/tree",
    ];
    rest.map(|rest| format!("{WORKSPACE}{rest}")).into()
}
