use std::sync::Mutex;

use anyhow::Result;
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use zettel_api::{BlockContent, ThreadId};
use zettel_collab::Position;
use zettel_db::body::{NewRevision, Opened, PageContent};
use zettel_doc::markdown::parse;
use zettel_test_support::fixtures::paragraph;
use zettel_test_support::{TestDb, until, until_equal};

use super::replacing::IN_PASSING;
use super::*;
use crate::content::memory::replacing;
use crate::content::testing::Stage;

const MIB: usize = 1 << 20;

impl Writing<'_> {
    /// At the end, whatever is there.
    pub(in crate::content) async fn append(
        &self,
        blocks: Vec<Block>,
    ) -> Result<BodyPoint, AppError> {
        self.add(blocks, None, Expected::Any).await
    }
}

/// One line, whatever was there.
struct OneLine;

/// These blocks.
struct Becomes(Vec<Block>);

/// One line, but each time somebody types before it is there: whoever hears which version this is made of says when they
/// have.
struct TooSlow(mpsc::Sender<(BodyPoint, oneshot::Sender<()>)>);

impl Change for Becomes {
    type Note = ();

    fn takes(&self) -> usize {
        0
    }

    async fn make(
        &self,
        _: &Arc<Content>,
        _: &KnownThreads,
        _: &Claim,
    ) -> Result<(Wanted, ()), AppError> {
        let blocks = self.0.clone();
        let new_bytes = held(&blocks);
        Ok((Wanted { blocks, new_bytes }, ()))
    }
}

impl Change for TooSlow {
    type Note = ();

    fn takes(&self) -> usize {
        0
    }

    async fn make(
        &self,
        there: &Arc<Content>,
        known: &KnownThreads,
        claim: &Claim,
    ) -> Result<(Wanted, ()), AppError> {
        let (typed, somebody_has) = oneshot::channel();
        self.0.send((there.at, typed)).await.unwrap();
        somebody_has.await.unwrap();
        OneLine.make(there, known, claim).await
    }
}

/// One line, and at the first try a thread of the page is deleted before that is there, and somebody types.
struct ThreadGoes<'a> {
    page: &'a Writing<'a>,
    test_db: &'a TestDb,
    /// The threads that each try was told of.
    told: Mutex<Vec<KnownThreads>>,
}

impl Change for ThreadGoes<'_> {
    type Note = ();

    fn takes(&self) -> usize {
        0
    }

    async fn make(
        &self,
        there: &Arc<Content>,
        known: &KnownThreads,
        claim: &Claim,
    ) -> Result<(Wanted, ()), AppError> {
        let tries = {
            let mut told = self.told.lock().unwrap();
            told.push(known.clone());
            told.len()
        };
        if tries == 1 {
            let gone = self.test_db.run("DELETE FROM comment_threads", &[]);
            gone.await.map_err(AppError::Internal)?;
            self.page.append(vec![paragraph("typed")]).await?;
        }
        OneLine.make(there, known, claim).await
    }
}

impl Change for OneLine {
    type Note = ();

    fn takes(&self) -> usize {
        0
    }

    async fn make(
        &self,
        _: &Arc<Content>,
        _: &KnownThreads,
        _: &Claim,
    ) -> Result<(Wanted, ()), AppError> {
        let blocks = vec![paragraph("short")];
        let new_bytes = held(&blocks);
        Ok((Wanted { blocks, new_bytes }, ()))
    }
}

fn two_mib() -> Vec<Block> {
    vec![paragraph(&"many words ".repeat(MIB / 11 / 8)); 16]
}

/// Why versions of the page are kept, but for those that a room keeps from time to time.
async fn causes(stage: &Stage) -> Result<Vec<Option<String>>> {
    let causes = "SELECT cause FROM page_revision WHERE page_id = $1::uuid AND cause <> 'auto'";
    let page = stage.pages.root.0.to_string();
    stage.test_db.texts(causes, &[&page]).await
}

async fn stored_at(page: &Writing<'_>) -> Result<BodyPoint> {
    let body = page.state.db().read_body(&page.page.body()).await?;
    match body {
        Opened::Body(read) => Ok(Position::new(read.body.generation, read.last).into()),
        Opened::Damaged(_) | Opened::Gone => anyhow::bail!("nothing is stored"),
    }
}

/// Somebody restores a large page while others type without a pause. They are faster at first, and wait then: the change
/// is made, what they typed meanwhile comes after it, and the tries that came to nothing cost nothing.
#[tokio::test]
async fn whoever_types_waits_for_a_change_that_they_were_faster_than() -> Result<()> {
    let stage = Stage::new().await?;
    let page = Writing::begin(&stage.state, &stage.scope, stage.pages.root).await?;
    page.append(two_mib()).await?;
    // Enough for one try, and not for two.
    page.room.spend(251 * MIB).unwrap();
    let (made_of, mut each) = mpsc::channel(1);
    let mut typing: JoinSet<Result<BodyPoint, AppError>> = JoinSet::new();
    let replace = async {
        let slow = TooSlow(made_of);
        page.replace(Expected::Any, &slow).await
    };
    let types = async {
        while let Some((before, typed)) = each.recv().await {
            let (state, scope, id) = (stage.state.clone(), stage.scope.clone(), page.id());
            typing.spawn(async move {
                let page = Writing::begin(&state, &scope, id).await?;
                page.append(vec![paragraph("typed")]).await
            });
            // It is on the page, or comes before whatever is sent to the room after this.
            until("somebody has typed", async || {
                Ok(stored_at(&page).await? != before || page.room.waiting() > 0)
            })
            .await?;
            typed.send(()).unwrap();
        }
        anyhow::Ok(())
    };
    let (replaced, typed) = tokio::join!(replace, types);
    typed?;
    assert!(replaced?.kept.is_some());
    assert_eq!(causes(&stage).await?, [Some("before_replace".to_owned())]);
    let typing = typing.join_all().await;
    assert_eq!(typing.len(), IN_PASSING + 1);
    typing.into_iter().collect::<Result<Vec<_>, _>>()?;
    let (now, claim) = stored::read(&stage.state, &page.page).await?;
    drop(claim);
    let said: Vec<_> = now.blocks.iter().map(|it| it.content.clone()).collect();
    assert_eq!(said, ["short", "typed"].map(|line| paragraph(line).content));

    drop(page);
    stage.close().await
}

/// A version that is restored while a thread is deleted would bring back the mark of that thread, which the room
/// refuses: each try goes by the threads that the page has then.
#[tokio::test]
async fn each_try_knows_the_threads_that_the_page_has_then() -> Result<()> {
    let stage = Stage::new().await?;
    let page = Writing::begin(&stage.state, &stage.scope, stage.pages.root).await?;
    page.append(vec![paragraph("a line")]).await?;
    let thread = ThreadId::generate();
    let stands = "INSERT INTO comment_threads
                         (workspace_id, id, page_id, anchor, created_by, marked_generation, marked_seq)
                  SELECT workspace_id, $1::uuid, id, 'text', $3::uuid, 1, 1 FROM pages WHERE id = $2::uuid";
    let (at, by) = (stage.pages.root, stage.world.a.member.id);
    let ids = [thread.0, at.0, by.0].map(|id| id.to_string());
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    stage.test_db.run(stands, &ids).await?;
    let change = ThreadGoes {
        page: &page,
        test_db: &stage.test_db,
        told: Mutex::default(),
    };
    page.replace(Expected::Any, &change).await?;
    let told = change.told.into_inner().unwrap();
    assert_eq!(
        told,
        [KnownThreads::from_iter([thread]), KnownThreads::default()]
    );

    drop(page);
    stage.close().await
}

/// Nothing shows beforehand that the room will refuse this: the blocks that are stored have something that the document
/// has not.
#[tokio::test]
async fn a_change_that_the_room_refuses_leaves_no_version() -> Result<()> {
    let stage = Stage::new().await?;
    let page = Writing::begin(&stage.state, &stage.scope, stage.pages.root).await?;
    let at: Position = page.append(vec![paragraph("a line")]).await?.into();
    let poll = Block::new(BlockContent::Unsupported {
        name: "poll".into(),
        text: "Which day?".into(),
    });
    let content = PageContent::new(vec![paragraph("a line"), poll.clone()]);
    let body = page.page.body();
    // The room stores its own blocks for this entry as soon as it can, and a version. From then on it has nothing to do.
    let id = stage.pages.root.0.to_string();
    // The snapshot is the last that it stores.
    let settled = "SELECT snapshot_seq::text FROM page_doc WHERE page_id = $1::uuid";
    let last = vec![Some(at.seq.get().to_string())];
    until_equal("the page is settled", &last, async || {
        stage.test_db.texts(settled, &[&id]).await
    })
    .await?;
    let blocks = serde_json::to_string(&[paragraph("a line"), poll.clone()])?;
    let instead = "UPDATE page_projection SET blocks = $2::jsonb WHERE page_id = $1::uuid";
    assert_eq!(stage.test_db.run(instead, &[&id, &blocks]).await?, 1);
    let none = "DELETE FROM page_revision WHERE page_id = $1::uuid";
    stage.test_db.run(none, &[&id]).await?;
    let refused = async || {
        let wanted = Becomes(vec![paragraph("another"), poll.clone()]);
        let replaced = page.replace(Expected::Any, &wanted).await;
        assert!(
            matches!(replaced, Err(AppError::BadRequest { .. })),
            "{replaced:?}"
        );
    };
    refused().await;
    assert_eq!(causes(&stage).await?, []);

    let cause = VersionCause::Auto;
    let auto = NewRevision { at, cause, content };
    let turn = replacing(&stage.state, body).await?;
    page.store.capture_revision(&turn, auto.clone()).await?;
    drop(turn);
    refused().await;
    let turn = replacing(&stage.state, body).await?;
    let there = page.store.capture_revision(&turn, auto).await?;
    drop(turn);
    assert_eq!(there.and_then(|kept| kept.was), Some(cause));

    drop(page);
    stage.close().await
}

/// Somebody replaces the text, others type and are faster, and the version before it is taken back. Whoever wrote before that
/// is named by the version that is kept when the page settles, although it was to be kept while the other one was there.
#[tokio::test]
async fn a_version_that_is_taken_back_takes_no_author_along() -> Result<()> {
    let stage = Stage::new().await?;
    let id = stage.pages.root;
    let page = Writing::begin(&stage.state, &stage.scope, id).await?;
    let body = page.page.body();
    let turn = replacing(&stage.state, body).await?;
    let other = stage.scope_of(&stage.world.a.admin).await?;
    let theirs = Writing::begin(&stage.state, &other, id).await?;
    let one: Position = page.append(vec![paragraph("one")]).await?.into();
    theirs.append(vec![paragraph("two")]).await?;
    let before = NewRevision {
        at: one,
        cause: VersionCause::BeforeReplace,
        content: PageContent::new(vec![paragraph("one")]),
    };
    let kept = page.store.capture_revision(&turn, before).await?;
    let ids = id.0.to_string();
    // The page settles, and would keep a version now.
    let settled = "SELECT count(*)::text FROM page_projection WHERE page_id = $1::uuid";
    let once = vec![Some("1".to_owned())];
    until_equal("the page is settled", &once, async || {
        stage.test_db.texts(settled, &[&ids]).await
    })
    .await?;
    page.take_back(&turn, kept.unwrap()).await;
    drop(turn);
    // One more is kept when everybody has left.
    drop((page, theirs));
    let named = "SELECT DISTINCT person::text FROM page_revision, unnest(contributors) person
                  WHERE page_id = $1::uuid ORDER BY 1";
    let mut both = [&stage.world.a.member, &stage.world.a.admin].map(|who| who.id.0.to_string());
    both.sort();
    until_equal("both are named", &both.map(Some).to_vec(), async || {
        stage.test_db.texts(named, &[&ids]).await
    })
    .await?;
    assert_eq!(causes(&stage).await?, []);
    stage.close().await
}

/// The names of the headings are read before the room is asked. A link that somebody puts into one just then has a name
/// that nobody has looked up.
#[tokio::test]
async fn a_heading_that_gets_a_link_meanwhile_is_found_by_its_name() -> Result<()> {
    let stage = Stage::new().await?;
    let page = Writing::begin(&stage.state, &stage.scope, stage.pages.root).await?;
    let before = page.headings().await?;
    let link = format!(
        "# Ask in [Budget](zettel:page/{})\n\nWhen?\n\n# Home\n",
        stage.pages.child.0
    );
    page.append(parse(&link, &Names::default())?.blocks).await?;
    let heading = |words: &str| HeadingWords::try_from(words.to_owned());
    let line = || vec![paragraph("Now")];
    page.add_under(heading("Ask in Budget")?, line(), before, Expected::Any)
        .await?;
    let (there, claim) = stored::read(&stage.state, &page.page).await?;
    drop(claim);
    let said: Vec<_> = there.blocks.iter().map(|it| it.content.clone()).collect();
    let at = |words: &str| {
        let line = paragraph(words).content;
        said.iter().position(|it| *it == line)
    };
    assert!(at("When?").is_some(), "{said:?}");
    assert_eq!(at("Now"), at("When?").map(|when| when + 1), "{said:?}");

    // One that nobody has changed is refused at once, in the words about headings.
    let now = page.headings().await?;
    let nowhere = page.add_under(heading("Garden")?, vec![], now, Expected::Any);
    let nowhere = nowhere.await;
    let is_about_it =
        matches!(&nowhere, Err(AppError::BadRequest { field, .. }) if field == "heading");
    assert!(is_about_it, "{nowhere:?}");

    drop(page);
    stage.close().await
}

/// It may be the way back.
#[test]
fn only_a_change_that_was_certainly_not_made_is_taken_for_none() {
    let lost = DbError::OutcomeUnknown(anyhow::anyhow!("no answer"));
    assert!(!has_changed_nothing::<()>(&Err(lost.into())));
    assert!(!has_changed_nothing(&Ok(Some(()))));
    assert!(has_changed_nothing::<()>(&Ok(None)));
    assert!(has_changed_nothing::<()>(&Err(AppError::PageBusy)));
}

/// Somebody could fill the disk with versions of a large page that each get a short line instead.
#[tokio::test]
async fn what_is_added_and_what_is_kept_counts_before_it_is_stored() -> Result<()> {
    let stage = Stage::new().await?;
    let (state, page) = (&stage.state, stage.pages.root);
    let page = Writing::begin(state, &stage.scope, page).await?;
    let at = page.append(two_mib()).await?;
    // One MiB is left, and some KiB more with every second.
    page.room.spend(253 * MIB).unwrap();
    let added = page.append(two_mib()).await;
    assert!(
        matches!(added, Err(AppError::RateLimited { .. })),
        "{added:?}"
    );
    let replaced = page.replace(Expected::Any, &OneLine).await;
    assert!(
        matches!(replaced, Err(AppError::RateLimited { .. })),
        "{replaced:?}"
    );
    let (now, _) = stored::read(state, &page.page).await?;
    assert_eq!(now.at, at);
    let kept = "SELECT count(*)::text FROM page_revision
                 WHERE page_id = $1::uuid AND cause = 'before_replace'";
    let kept = stage
        .test_db
        .texts(kept, &[&stage.pages.root.0.to_string()])
        .await?;
    assert_eq!(kept, [Some("0".to_owned())]);
    page.append(vec![paragraph("a line")]).await?;

    drop(page);
    stage.close().await
}
