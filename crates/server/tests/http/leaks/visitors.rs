//! Whoever has a public link asks for everything there is, in every workspace, and hears of nothing but what the
//! link shows.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context as _, Result, bail, ensure};
use axum::body::Bytes;
use axum::http::{HeaderValue, Method, StatusCode, header};
use futures_util::future::try_join_all;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;
use zettel_api::{ApiErrorCode, PublicPageList, PublicRowList, RowGroup, Thread};
use zettel_test_support::TestDb;

use super::known::{Known, ids_in, marks, names_only};
use super::people::{Caller, Stage};
use super::truth::{EDIT, FULL, File, Page, Truth};
use crate::described;
use crate::support::{Answer, App};

/// What the routes for visitors begin with.
pub(super) const ROUTES: &str = "/api/shared/";

/// A secret that never was one of a link.
const NEVER: &str = "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct PublicLink {
    pub(super) workspace: Uuid,
    pub(super) id: Uuid,
    pub(super) page: Uuid,
    shows: String,
    kept_by: Uuid,
    /// Of the secret in its address, in hexadecimal digits.
    pub(super) hash: String,
}

/// Gives every link a secret that can be known from its id, by replacing its hash: what the server has given out is
/// not known here. An address that was sealed before does not match the new hash, so from then on the server says
/// that it was shown once, until the link gets a new address.
const KNOWN_SECRETS: &str = "UPDATE public_links
    SET secret_sha256 = sha256(convert_to(encode(sha256(convert_to(id::text, 'UTF8')), 'hex'), 'UTF8'))";
const SECRETS: &str =
    "SELECT id || ' ' || encode(sha256(convert_to(id::text, 'UTF8')), 'hex') FROM public_links";

/// Every preview gets a picture, which has the id of the preview, and every second page shows the link that all
/// pages have a preview of as a card. Each of these does nothing the second time.
const CARDS: [&str; 4] = [
    "INSERT INTO blobs (workspace_id, id, store_id, state, size_bytes, sha256, media_type, charged_bytes)
     SELECT workspace_id, id, 1, 'picture', 14, sha256(convert_to(id::text, 'UTF8')), 'image/gif', storage_charge(14)
       FROM link_previews WHERE picture_id IS NULL AND fetched_at IS NOT NULL",
    "INSERT INTO blob_chunks (workspace_id, blob_id, seq, data)
     SELECT workspace_id, id, 0, convert_to('GIF89a picture', 'UTF8') FROM blobs WHERE state = 'picture'
         ON CONFLICT DO NOTHING",
    "UPDATE link_previews SET picture_id = id WHERE picture_id IS NULL AND fetched_at IS NOT NULL",
    "UPDATE page_projection SET blocks = blocks || jsonb_build_array(jsonb_build_object('id', NULL, 'indent', 0,
            'content', jsonb_build_object('type', 'link_preview', 'text', jsonb_build_array(jsonb_build_object(
                'type', 'text', 'text', 'One of them', 'marks', jsonb_build_array(jsonb_build_object(
                    'type', 'link', 'href', 'https://example.org/one')))))))
      WHERE page_id IN (SELECT id FROM (SELECT id, row_number() OVER (ORDER BY id) AS number FROM pages) p
                         WHERE number % 2 = 0)
        AND NOT blocks @> jsonb_build_array(jsonb_build_object('content',
            jsonb_build_object('type', 'link_preview')))",
];
const PREVIEWS: &str =
    "SELECT concat_ws(' ', page_id, id, href, coalesce(title, '')) FROM link_previews
                         WHERE picture_id = id";

/// What was found behind a link of a page. Its picture has the same id.
struct Preview {
    page: Uuid,
    id: Uuid,
    href: String,
    title: String,
}

/// How many links are asked with at the same time.
const AT_ONCE: usize = 4;

/// How many pages of other workspaces each asks for.
const ELSEWHERE: usize = 3;

/// The text of each page as it is settled.
type Settled = BTreeMap<Uuid, String>;

/// What is stored of the pages that a link can show: their text, and what the server found behind their links.
type Stored<'a> = (&'a Settled, &'a [Preview]);

/// Everything about one link.
struct Visitor<'a> {
    app: App,
    secret: &'a str,
    truth: &'a Truth,
    settled: &'a Settled,
    /// Those that are asked for.
    pages: Vec<&'a Page>,
    /// Those that the link shows. None for one that has ended.
    shown: BTreeSet<Uuid>,
    previews: &'a [Preview],
    known: Known,
    /// The answer for a page or a file that does not exist.
    nothing: Answer,
    /// The databases whose columns and values the link shows: none for most links.
    databases: BTreeSet<Uuid>,
}

/// Returns with how many links it was seen that a visitor hears nothing of comments: whoever keeps a link has
/// to be at a browser here for that.
pub(super) async fn everything(stage: &Stage, truth: &Truth) -> Result<usize> {
    let db = &stage.db;
    db.run(KNOWN_SECRETS, &[]).await?;
    for sql in CARDS {
        db.run(sql, &[]).await?;
    }
    let previews = db.texts(PREVIEWS, &[]).await?.into_iter().flatten();
    let previews = previews.map(|line| {
        let mut words = line.splitn(4, ' ');
        let mut word = || words.next().context("a preview has four words");
        Ok(Preview {
            page: word()?.parse()?,
            id: word()?.parse()?,
            href: word()?.to_owned(),
            title: word()?.to_owned(),
        })
    });
    let previews: Vec<Preview> = previews.collect::<Result<_>>()?;
    let secrets = db.texts(SECRETS, &[]).await?.into_iter().flatten();
    let secrets = secrets.map(|line| {
        let (id, secret) = line.split_once(' ').context("no secret")?;
        Ok((id.parse()?, secret.to_owned()))
    });
    let secrets: BTreeMap<Uuid, String> = secrets.collect::<Result<_>>()?;
    let settled = "SELECT page_id || ' ' || blocks::text FROM page_projection";
    let settled = db.texts(settled, &[]).await?.into_iter().flatten();
    let settled = settled.map(|line| {
        let (page, text) = line.split_once(' ').context("no text")?;
        Ok((page.parse()?, text.to_owned()))
    });
    let settled: Settled = settled.collect::<Result<_>>()?;
    let stored: Stored = (&settled, previews.as_slice());
    let asks = async |secret: &str, link: Option<&PublicLink>| -> Result<()> {
        let visitor = Visitor::new(db, (secret, link), truth, stored).await?;
        let asked = visitor.ask_for_everything().await;
        asked.with_context(|| format!("with the link {link:?}"))
    };
    asks(NEVER, None).await?;
    ensure!(!truth.public_links.is_empty(), "there are no links");
    for some in truth.public_links.chunks(AT_ONCE) {
        let asked = some.iter().map(async |link| {
            let secret = secrets.get(&link.id).context("no secret")?;
            asks(secret, Some(link)).await
        });
        try_join_all(asked).await?;
    }
    // One after the other: each compares what is there before and after.
    let mut commented = 0;
    for link in truth.public_links.iter().filter(|link| truth.is_good(link)) {
        let secret = secrets.get(&link.id).context("no secret")?;
        let unmoved = hears_nothing_of_comments(stage, (truth, stored), (secret, link)).await;
        let unmoved = unmoved.with_context(|| format!("with the link {link:?}"))?;
        commented += usize::from(unmoved);
    }
    Ok(commented)
}

/// One answer to a visitor: its status, what it says of how new it is, and its bytes.
type Shown = (StatusCode, [Option<HeaderValue>; 2], Bytes);

/// What is said about a page is nothing to a visitor: not a word of it, not that it is there, not how much of it
/// and not when. Whoever keeps a link begins a thread on each page that it shows, answers in it and resolves it,
/// and every answer to a visitor is then what it was before, byte for byte. `false` if whoever keeps the link is
/// nobody who asks here.
async fn hears_nothing_of_comments(
    stage: &Stage,
    (truth, stored): (&Truth, Stored<'_>),
    (secret, link): (&str, &PublicLink),
) -> Result<bool> {
    let at_a_browser = |it: &&Caller| it.user == link.kept_by && it.token().is_none();
    let Some(keeper) = stage.callers.iter().find(at_a_browser) else {
        return Ok(false);
    };
    let visitor = || Visitor::new(&stage.db, (secret, Some(link)), truth, stored);
    let before = visitor().await?;
    let seen = before.all_that_is_shown().await?;
    let mut begun = 0;
    let commented = before.shown.iter().filter_map(|page| truth.page(*page));
    for page in commented.filter(|page| truth.person_on_page(keeper.user, page) >= EDIT) {
        let threads = format!(
            "/api/workspaces/{}/pages/{}/threads",
            link.workspace, page.id
        );
        // A word that no thing of the stage has: an answer that had it would be seen for that, too.
        let text = json!([{ "type": "text", "text": "SAID-0.", "marks": [] }]);
        let first = json!({ "text": text });
        let began = keeper
            .send(&stage.app, Method::POST, &threads, &first)
            .await?;
        ensure!(began.status == StatusCode::CREATED, "{began:?}");
        let thread = format!("{threads}/{}", began.json::<Thread>()?.id.0);
        for (method, rest, body) in [
            (Method::POST, "/comments", json!({ "text": text })),
            (Method::PUT, "/state", json!({ "state": "resolved" })),
        ] {
            let uri = format!("{thread}{rest}");
            let done = keeper.send(&stage.app, method, &uri, &body).await?;
            ensure!(done.status.is_success(), "{uri}: {done:?}");
        }
        begun += 1;
    }
    ensure!(begun > 0, "nothing was said about what the link shows");
    let after = visitor().await?.all_that_is_shown().await?;
    ensure!(
        after == seen,
        "a visitor can tell that something was said: {seen:?} became {after:?}"
    );
    Ok(true)
}

impl Truth {
    /// Whether a public link is good: whoever keeps it has full access to its page, which is not in the trash.
    pub(super) fn is_good(&self, link: &PublicLink) -> bool {
        self.page(link.page).is_some_and(|page| {
            page.trash_root.is_none() && self.person_on_page(link.kept_by, page) == FULL
        })
    }

    /// Whether anybody can read it.
    pub(super) fn is_shown(&self, page: &Page) -> bool {
        let mut links = self.public_links.iter();
        links.any(|link| self.is_good(link) && self.shows(link, page))
    }

    /// Fails if there is a link that opens nothing any more: it could come back.
    pub(super) fn every_link_has_somebody_to_answer_for_it(&self) -> Result<()> {
        let dead: Vec<_> = (self.public_links.iter())
            .filter(|link| !self.is_good(link))
            .collect();
        ensure!(dead.is_empty(), "these links have ended: {dead:?}");
        Ok(())
    }

    /// Whether a public link shows a page: it goes up from there to the page of the link, and nothing on the way
    /// stands alone or is in the trash.
    pub(super) fn shows(&self, link: &PublicLink, page: &Page) -> bool {
        let mut at = page;
        loop {
            if at.trash_root.is_some() {
                return false;
            }
            if at.id == link.page {
                return page.id == link.page || link.shows != "page";
            }
            let own = self.lists.iter().find(|list| list.page == Some(at.id));
            let above = at.parent.and_then(|parent| self.page(parent));
            let Some(above) = above.filter(|_| own.is_none_or(|list| !list.stands_alone)) else {
                return false;
            };
            at = above;
        }
    }
}

impl<'a> Visitor<'a> {
    /// On a server of its own: each counts how much visitors ask for.
    async fn new(
        db: &TestDb,
        (secret, link): (&'a str, Option<&PublicLink>),
        truth: &'a Truth,
        (settled, previews): Stored<'a>,
    ) -> Result<Self> {
        let link = link.filter(|link| truth.is_good(link));
        let shows = |page: &&Page| link.is_some_and(|link| truth.shows(link, page));
        let shown: Vec<_> = truth.pages.iter().filter(shows).collect();
        let mut known = Known::default();
        for page in &shown {
            known.ids.insert(page.id);
            // Not its other names, which are for search.
            known.marks.extend(marks(&page.title));
            let text = settled.get(&page.id).map_or("", String::as_str);
            known.marks.extend(marks(text));
            // None that the text refers to. But one that somebody has typed is a word like any other.
            for word in words(&serde_json::from_str(text).unwrap_or_default()) {
                known.ids.extend(ids_in(&word));
            }
            // What was found behind a link that the text shows as a card, with its picture.
            for card in previews.iter().filter(|it| is_card(it, page.id, text)) {
                known.ids.insert(card.id);
                known.marks.extend(marks(&card.title));
            }
            let files = truth.files.iter().filter(|file| is_in(file, page.id, text));
            for file in files {
                known.ids.insert(file.id);
                known.marks.extend(file.marks());
            }
        }
        let pages_shown: BTreeSet<Uuid> = shown.iter().map(|page| page.id).collect();
        let shows_values = link.is_some_and(|link| link.shows == "page_below_and_values");
        let databases = if shows_values {
            truth.databases.among(&pages_shown)
        } else {
            BTreeSet::new()
        };
        known = known.and(truth.databases.for_visitors(&databases)).and(
            truth
                .properties
                .for_visitors((truth, &databases), &pages_shown),
        );
        let workspace = link.map(|link| link.workspace);
        let (mut pages, others): (Vec<_>, Vec<_>) =
            (truth.pages.iter()).partition(|page| Some(page.workspace) == workspace);
        pages.extend(others.into_iter().take(ELSEWHERE));
        let app = App::new(db);
        let nothing = Uuid::now_v7();
        let uri = format!("{ROUTES}{secret}/pages/{nothing}");
        Ok(Self {
            nothing: app.call(Method::GET, &uri).send().await?,
            app,
            secret,
            truth,
            settled,
            pages,
            shown: pages_shown,
            databases,
            previews,
            known,
        })
    }

    /// Fails if the answer names what is not known, if it is there and should not be, or the other way round.
    async fn ask(&self, rest: &str, nothing: &Answer, is_there: bool) -> Result<Answer> {
        let uri = format!("{ROUTES}{}{rest}", self.secret);
        let answer = self.app.call(Method::GET, &uri).send().await?;
        ensure!(
            answer.status.is_success() == is_there,
            "{rest} is there: {is_there}, and {answer:?}"
        );
        if is_there {
            names_only(&self.known, &answer).context(uri)?;
        } else {
            names_only(&Known::default(), &answer)?;
            ensure!(
                (answer.status, &answer.body) == (nothing.status, &nothing.body),
                "{rest} can be told from nothing: {answer:?}"
            );
        }
        Ok(answer)
    }

    /// All that the link gives of the pages that it shows, by the rest of each address.
    async fn all_that_is_shown(&self) -> Result<BTreeMap<String, Shown>> {
        let of_page = |page: &Uuid| [format!("/pages/{page}"), format!("/pages/{page}/below")];
        let rests = std::iter::once(String::new()).chain(self.shown.iter().flat_map(of_page));
        let mut shown = BTreeMap::new();
        for rest in rests {
            let answer = self.ask(&rest, &self.nothing, true).await?;
            let says = [header::ETAG, header::LAST_MODIFIED];
            let says = says.map(|name| answer.headers.get(name).cloned());
            shown.insert(rest, (answer.status, says, answer.body));
        }
        Ok(shown)
    }

    async fn ask_for_everything(&self) -> Result<()> {
        let refused = if self.shown.is_empty() {
            (410, ApiErrorCode::LinkInvalid)
        } else {
            (404, ApiErrorCode::NotFound)
        };
        ensure!(self.nothing.refused_as()? == refused, "{:?}", self.nothing);
        for operation in described::catalog()?.operations() {
            match operation.path.as_str().strip_prefix(ROUTES) {
                None => {}
                Some("{secret}") => {
                    self.ask("", &self.nothing, !self.shown.is_empty()).await?;
                }
                Some("{secret}/pages/{page_id}") => {
                    for page in &self.pages {
                        let rest = format!("/pages/{}", page.id);
                        let is_shown = self.shown.contains(&page.id);
                        self.ask(&rest, &self.nothing, is_shown).await?;
                    }
                }
                Some("{secret}/pages/{page_id}/below") => self.lists().await?,
                Some("{secret}/pages/{page_id}/rows") => self.rows().await?,
                Some("{secret}/pages/{page_id}/files/{file_id}") => self.files().await?,
                Some(other) => bail!("teach this test what {other} is"),
            }
        }
        Ok(())
    }

    /// The list below each page has all that the link shows, and nothing else.
    async fn lists(&self) -> Result<()> {
        for page in &self.pages {
            let rest = format!("/pages/{}/below", page.id);
            let is_shown = self.shown.contains(&page.id);
            let answer = self.ask(&rest, &self.nothing, is_shown).await?;
            if !is_shown {
                continue;
            }
            let list: PublicPageList = answer.json()?;
            let below = self.truth.pages.iter();
            let below =
                below.filter(|it| it.parent == Some(page.id) && self.shown.contains(&it.id));
            let expected: BTreeSet<_> = below.map(|it| it.id).collect();
            let found: BTreeSet<_> = list.items.iter().map(|it| it.page_id.0).collect();
            ensure!(found == expected, "below {}: {found:?}", page.title);
        }
        Ok(())
    }

    /// Every view that there is, of every page: only those of a database whose values the link shows have rows, and those are the ones
    /// that it shows, each once, however small the parts are.
    async fn rows(&self) -> Result<()> {
        let views = &self.truth.databases.views;
        let others = [(Uuid::nil(), Uuid::now_v7())];
        for page in &self.pages {
            for (database, view) in views.iter().chain(&others) {
                let is_there = *database == page.id && self.databases.contains(database);
                // Of other pages, one view of a database and one that is none.
                let is_asked = is_there || *database == page.id || database.is_nil();
                if is_asked {
                    self.view(page, *view, is_there).await?;
                }
            }
        }
        Ok(())
    }

    async fn view(&self, page: &Page, view: Uuid, is_there: bool) -> Result<()> {
        let rest = format!("/pages/{}/rows?view_id={view}", page.id);
        let uri = format!("{ROUTES}{}{rest}", self.secret);
        let answer = self.app.call(Method::GET, &uri).send().await?;
        if !is_there {
            self.ask(&rest, &self.nothing, false).await?;
            return Ok(());
        }
        let list: PublicRowList = answer.json().with_context(|| uri.clone())?;
        // What stands for a person in a group says nothing of who it is: it is no id of anything.
        let mut known = self.known.clone();
        for group in &list.groups {
            let RowGroup::Thing(id) = group.group.group() else {
                continue;
            };
            ensure!(
                !self.truth.accounts.contains(&id),
                "{uri} has an account in it"
            );
            known.ids.insert(id);
        }
        names_only(&known, &answer).with_context(|| uri.clone())?;
        let expected = self.truth.pages.iter();
        let expected =
            expected.filter(|it| it.parent == Some(page.id) && self.shown.contains(&it.id));
        let expected: BTreeSet<Uuid> = expected.map(|it| it.id).collect();
        ensure!(list.count as usize == expected.len(), "{uri}: {list:?}");
        let mut found = BTreeSet::new();
        let groups = list
            .groups
            .iter()
            .map(|group| (Some(group.group), group.count));
        let lists: Vec<_> = if list.groups.is_empty() {
            vec![(None, list.count)]
        } else {
            groups.collect()
        };
        for (group, count) in lists {
            let of_group = group.map_or(String::new(), |group| {
                format!("&group={}", String::from(group))
            });
            let (mut after, mut rows) = (String::new(), Vec::new());
            while rows.len() <= expected.len() {
                let rest = format!("{rest}{of_group}&limit=1{after}");
                let uri = format!("{ROUTES}{}{rest}", self.secret);
                let part = self.app.call(Method::GET, &uri).send().await?;
                names_only(&known, &part).with_context(|| uri.clone())?;
                let part: PublicRowList = part.json()?;
                rows.extend(part.items.iter().map(|row| row.page_id.0));
                let Some(next) = part.next else { break };
                after = format!("&after={}", next.0);
            }
            ensure!(rows.len() == count as usize, "{uri}: {rows:?}");
            found.extend(rows);
        }
        ensure!(found == expected, "{uri}: {found:?}");
        Ok(())
    }

    /// Each file by the address of its own page, and by that of another one.
    async fn files(&self) -> Result<()> {
        let some_page = self.truth.pages.first().context("no pages")?.id;
        let at = |page: Uuid, file: Uuid| format!("/pages/{page}/files/{file}?disposition=inline");
        let nothing = format!("{ROUTES}{}{}", self.secret, at(some_page, Uuid::now_v7()));
        let nothing = self.app.call(Method::GET, &nothing).send().await?;
        ensure!(nothing.status != StatusCode::OK, "{nothing:?}");
        for file in &self.truth.files {
            for page in self.pages.iter().map(|page| page.id) {
                let text = self.settled.get(&page).map_or("", String::as_str);
                let is_there = self.shown.contains(&page) && is_in(file, page, text);
                if page == file.page || page == some_page {
                    self.ask(&at(page, file.id), &nothing, is_there).await?;
                }
            }
        }
        // The picture of a preview, which is a file of no page: only where the text shows the card.
        for card in self.previews {
            for page in self.pages.iter().map(|page| page.id) {
                let text = self.settled.get(&page).map_or("", String::as_str);
                let is_there = self.shown.contains(&page) && is_card(card, page, text);
                if page == card.page || page == some_page {
                    self.ask(&at(page, card.id), &nothing, is_there).await?;
                }
            }
        }
        Ok(())
    }
}

/// What people have written in these blocks, without what the editor stores beside it.
fn words(blocks: &Value) -> Vec<String> {
    match blocks {
        Value::Array(items) => items.iter().flat_map(words).collect(),
        Value::Object(fields) => {
            let fields = fields
                .iter()
                .flat_map(|(name, value)| match value.as_str() {
                    Some(word) if ["text", "alt", "name"].contains(&name.as_str()) => {
                        vec![word.to_owned()]
                    }
                    Some(_) | None => words(value),
                });
            fields.collect()
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => Vec::new(),
    }
}

/// Whether a file belongs to the page and is in its text.
fn is_in(file: &File, page: Uuid, text: &str) -> bool {
    file.page == page && ids_in(text).contains(&file.id)
}

/// Whether a preview belongs to the page, and the settled text shows its link as a card.
fn is_card(preview: &Preview, page: Uuid, text: &str) -> bool {
    let blocks: Value = serde_json::from_str(text).unwrap_or_default();
    // Such a block has a line that is its link, so the first piece of it says where it leads.
    let shows = |block: &Value| {
        let content = &block["content"];
        let link = &content["text"][0]["marks"];
        let leads_there = |mark: &Value| mark["href"] == preview.href.as_str();
        (content["type"] == "link_preview" || content["type"] == "embed")
            && link
                .as_array()
                .is_some_and(|marks| marks.iter().any(leads_there))
    };
    preview.page == page
        && blocks
            .as_array()
            .is_some_and(|blocks| blocks.iter().any(shows))
}
