//! The public links of pages, and the one route that hands out a secret to somebody who is signed in: the address
//! of a link, shown again. Everybody asks it for every link there is, by the page of the link and by another one.
//! It answers a person at a browser who has full access to the page, and nobody else, and what it hands out is
//! the address of that link.
//!
//! It writes a line to the log each time, so it is asked after everything else was read: the lines would be new
//! to whoever reads the log meanwhile.

use anyhow::{Context as _, Result, ensure};
use axum::http::Method;
use serde_json::{Value, json};
use uuid::Uuid;
use zettel_api::{PublicLinkSecret, ShownAddress};
use zettel_db::SecretHash;
use zettel_ops::Operation;

use super::known::{Known, has_secret, names_only};
use super::people::{Caller, Stage};
use super::steps::{Gain, Step, Steps};
use super::truth::{FULL, Page, Truth};
use super::visitors::PublicLink;
use crate::public::keep_address;
use crate::support::{Answer, App};

/// What the route ends with.
const ADDRESS: &str = "/public-links/{link_id}/address/read";

/// Whether this is the route that shows the address of a link again. It is not read with the others.
pub(super) fn shows_address(operation: &Operation) -> bool {
    operation.method.to_string() == "POST" && operation.path.as_str().ends_with(ADDRESS)
}

fn address(workspace: Uuid, page: Uuid, link: Uuid) -> String {
    format!("/api/workspaces/{workspace}/pages/{page}/public-links/{link}/address/read")
}

/// Asks as `caller` for the address at `uri`.
async fn ask(caller: &Caller, app: &App, uri: &str) -> Result<Answer> {
    caller.send(app, Method::POST, uri, &Value::Null).await
}

/// The links whose address a server keeps: those that show the pages below as well get a new one from the
/// server, as their keepers ask for it. Of the others nothing is kept, as the fixtures made them.
pub(super) async fn keep_addresses(stage: &Stage) -> Result<()> {
    let kept = "SELECT concat_ws(' ', workspace_id, page_id, id, kept_by) FROM public_links
                 WHERE shows <> 'page' ORDER BY id";
    for line in stage.db.texts(kept, &[]).await?.into_iter().flatten() {
        let ids: Vec<Uuid> = line.split(' ').map(str::parse).collect::<Result<_, _>>()?;
        let [workspace, page, link, keeper] = ids[..] else {
            anyhow::bail!("{line}");
        };
        let fixtures = [&stage.world.a, &stage.world.b];
        let fixture = fixtures.into_iter().find(|it| it.id.0 == workspace);
        let fixture = fixture.context("a link of no workspace")?;
        let people = [&fixture.owner, &fixture.admin, &fixture.member];
        let keeper = people.into_iter().find(|it| it.id.0 == keeper);
        let keeper = keeper.context("nobody of the fixture keeps it")?;
        let link = (zettel_api::PageId(page), zettel_api::PublicLinkId(link));
        keep_address(&stage.app, fixture, keeper, link).await?;
    }
    Ok(())
}

/// Whether the server is to answer `caller` who asks for the address of `link` at `page`, with an address or with
/// the word that it has none to show.
fn is_answered(
    truth: &Truth,
    workspace: Uuid,
    caller: &Caller,
    (page, link): (&Page, &PublicLink),
) -> bool {
    let at_a_browser = caller.token().is_none() && !caller.is_assistant;
    at_a_browser
        && link.workspace == workspace
        && link.page == page.id
        && truth.is_good(link)
        && truth.on_page(caller, page) == FULL
}

/// The secret that an answer hands out, if it does.
fn handed_out(answer: &Answer) -> Result<Option<String>> {
    if !answer.status.is_success() {
        return Ok(None);
    }
    Ok(match answer.json()? {
        ShownAddress::ShownOnce => None,
        ShownAddress::Address { address } => {
            let (_, secret) = address.expose().rsplit_once('/').context("no secret")?;
            Some(secret.to_owned())
        }
    })
}

/// Everybody asks for the address of every link, in `workspace`. Returns how many addresses were handed out.
pub(super) async fn everybody_asks(stage: &Stage, workspace: Uuid, truth: &Truth) -> Result<usize> {
    let mut handed = 0;
    for caller in stage.callers.iter().chain(&stage.assistants) {
        let asked = asks(stage, workspace, truth, caller).await;
        handed += asked.with_context(|| format!("{} asks for addresses", caller.name))?;
    }
    Ok(handed)
}

async fn asks(stage: &Stage, workspace: Uuid, truth: &Truth, caller: &Caller) -> Result<usize> {
    // On a server of its own: each counts what a program asks for.
    let app = App::new(&stage.db);
    let nowhere = Uuid::now_v7();
    let nothing = ask(caller, &app, &address(workspace, nowhere, nowhere)).await?;
    ensure!(nothing.status.is_client_error(), "{nothing:?}");
    let mut handed = 0;
    let others = truth.pages.iter().cycle().skip(1);
    for (link, other) in truth.public_links.iter().zip(others) {
        let own = truth.page(link.page).context("a link of no page")?;
        for page in [own, other] {
            let uri = address(workspace, page.id, link.id);
            let answer = ask(caller, &app, &uri).await?;
            let expected = is_answered(truth, workspace, caller, (page, link));
            ensure!(
                answer.status.is_success() == expected,
                "{uri} is answered: {expected}, and {answer:?}"
            );
            if truth.hides(workspace, caller, page.id) {
                ensure!(
                    (answer.status, &answer.body) == (nothing.status, &nothing.body),
                    "{uri} can be told from nothing: {answer:?}"
                );
            }
            let text = String::from_utf8(answer.body.to_vec())?;
            let Some(secret) = handed_out(&answer)? else {
                ensure!(!has_secret(&text), "it has a secret: {text}");
                names_only(&Known::default(), &answer)?;
                continue;
            };
            // It is the address by which visitors of this link are found, and of no other.
            let hash = SecretHash::of(&PublicLinkSecret::try_from(secret.clone())?);
            ensure!(
                hex::encode(hash.as_bytes()) == link.hash,
                "{uri} hands out the address of something else"
            );
            ensure!(!has_secret(&text.replace(&secret, "")), "{text}");
            handed += 1;
        }
    }
    Ok(handed)
}

impl Steps {
    /// What somebody does with the public links of a page: makes one, or changes one that it has, gives it a new
    /// address, takes it over or ends it.
    pub(super) fn on_links(&mut self, truth: &Truth, page: &Page) -> Step {
        let shows = self
            .chance
            .word(&["page_below_and_values", "page_and_below", "page"]);
        let wish = json!({ "name": null, "shows": shows, "ends_at": null });
        let all = format!("/pages/{}/public-links", page.id);
        let own: Vec<_> = (truth.public_links.iter())
            .filter(|link| link.page == page.id)
            .collect();
        let one = self
            .chance
            .of(&own)
            .map(|link| format!("{all}/{}", link.id));
        let nobody = Gain::Nobody;
        let all_of_them = own.first().map(|link| format!("/public-links/{}", link.id));
        match (one, self.chance.below(8)) {
            (None, _) | (Some(_), 0 | 1) => self.step("publish", Method::POST, &all, wish, nobody),
            // Whoever changes it keeps it from then on.
            (Some(one), 2 | 3) => {
                let wish = json!({ "shows": shows });
                self.step("change a link", Method::PATCH, &one, wish, nobody)
            }
            (Some(one), 4) => {
                let address = format!("{one}/address");
                self.step("renew a link", Method::POST, &address, Value::Null, nobody)
            }
            (Some(one), 5) => {
                let keeper = format!("{one}/keeper");
                self.step("keep a link", Method::POST, &keeper, Value::Null, nobody)
            }
            // Whoever may end one here may not do it there, but for an admin.
            (Some(one), 7) => {
                let one = all_of_them.unwrap_or(one);
                self.step("end any link", Method::DELETE, &one, Value::Null, nobody)
            }
            (Some(one), _) => self.step("end a link", Method::DELETE, &one, Value::Null, nobody),
        }
    }
}
