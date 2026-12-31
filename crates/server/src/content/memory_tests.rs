use anyhow::Result;
use futures_util::FutureExt as _;
use zettel_api::{
    AccessLevel, BlockContent, ExportFormat, Inline, Mark, PublicLinkId, PublicLinkSecret,
    PublicLinkSettings, PublicReach,
};
use zettel_collab::{Position, StoredBody, fresh_document};
use zettel_db::SecretHash;
use zettel_db::public::{KeptAddress, LinkPlace, NewAddress};
use zettel_doc::blocks::{Copies, bring_back, compare, copy_of, links, read, seed, seed_again};
use zettel_doc::engine::{ClientId, DocEngine as _, OctoEngine, weigh_document};
use zettel_doc::markdown::{Names, Rewrite, render, rewrite, weigh_markdown};
use zettel_doc::schema::engine_config;
use zettel_test_support::until_equal;

use super::*;
use crate::Config;
use crate::collab::load;
use crate::content::share::for_visitor;
use crate::content::stored;
use crate::content::testing::Stage;
use crate::content::writing::Writing;
use crate::exports::testing::exported;

fn paragraph(text: Vec<Inline>) -> Block {
    Block::new(BlockContent::Paragraph { text })
}

fn text(text: &str, marks: Vec<Mark>) -> Inline {
    let text = text.to_owned();
    Inline::Text { text, marks }
}

/// The most that `work` takes at one moment.
fn peak<T>(work: impl FnOnce() -> T) -> usize {
    let taken = allocation_counter::measure(|| drop(work()));
    usize::try_from(taken.bytes_max).unwrap()
}

/// Everything that is done with a page, as the handlers do it, and which work they say it is.
fn done(blocks: &[Block]) -> Vec<(&'static str, usize, usize)> {
    let snapshot = seed(blocks).unwrap();
    let document = Size {
        weight: weigh_document(snapshot.as_bytes()).unwrap(),
        bytes: snapshot.as_bytes().len(),
    };
    let stored = StoredBody {
        snapshot: Some(snapshot.as_bytes().to_vec().into()),
        log: Vec::new(),
    };
    let json = serde_json::to_string(blocks).unwrap();
    let names = Names::default();
    let markdown = render(blocks, &names).unwrap().markdown + "\nmore\n";
    let tree = || load(&stored).unwrap().tree().unwrap();
    let of_json = Work::Blocks.takes(Size::of_json(&json));
    vec![
        (
            "read stored blocks",
            peak(|| {
                let blocks: Vec<Block> = serde_json::from_str(&json).unwrap();
                render(&blocks, &names).unwrap()
            }),
            of_json,
        ),
        (
            "change stored blocks",
            peak(|| {
                let blocks: Vec<Block> = serde_json::from_str(&json).unwrap();
                let new = rewrite(&blocks, &names, Rewrite::Whole(&markdown)).unwrap();
                (new, blocks)
            }),
            of_json + weigh_markdown(&markdown),
        ),
        (
            "export stored blocks",
            peak(|| {
                let blocks: Vec<Block> = serde_json::from_str(&json).unwrap();
                exported(blocks, ExportFormat::Markdown)
            }),
            of_json + for_export(Size::of_json(&json)),
        ),
        (
            "export stored blocks as HTML",
            peak(|| {
                let blocks: Vec<Block> = serde_json::from_str(&json).unwrap();
                exported(blocks, ExportFormat::Html)
            }),
            of_json + for_export(Size::of_json(&json)),
        ),
        (
            "export a document",
            peak(|| exported(read(&tree()), ExportFormat::Html)),
            Work::Document.takes(document) + for_export(document),
        ),
        (
            "compare two versions",
            peak(|| {
                let older: Vec<Block> = serde_json::from_str(&json).unwrap();
                let mut newer: Vec<Block> = serde_json::from_str(&json).unwrap();
                // Nearly all of them are at another place.
                newer.reverse();
                (compare(&older, &newer), older, newer)
            }),
            2 * of_json,
        ),
        (
            "bring back a version",
            peak(|| {
                let current: Vec<Block> = serde_json::from_str(&json).unwrap();
                let older = serde_json::from_str(&json).unwrap();
                let known = zettel_doc::blocks::KnownThreads::default();
                let (wanted, _) = bring_back(&current, older, &known);
                (wanted, current)
            }),
            2 * of_json,
        ),
        (
            "read a document",
            peak(|| render(&read(&tree()), &names).unwrap()),
            Work::Document.takes(document),
        ),
        (
            "begin again",
            peak(|| {
                let snapshot = seed_again(blocks).unwrap();
                (load(&stored).unwrap().tree().unwrap(), snapshot)
            }),
            Work::Anew.takes(Size::of_blocks(blocks)),
        ),
        (
            "copy",
            peak(|| {
                let tree = tree();
                drop(links(&read(&tree)));
                let copy = copy_of(&tree, &Copies::default());
                drop(tree);
                let config = engine_config();
                let made = fresh_document::<OctoEngine>(&copy, ClientId::random(), config);
                (made.unwrap(), serde_json::to_string(&read(&copy)).unwrap())
            }),
            Work::Copy.takes(document),
        ),
    ]
}

#[test]
fn nothing_takes_more_than_was_claimed_for_it() {
    let bold = |it: usize| {
        text(
            "a",
            if it.is_multiple_of(2) {
                vec![]
            } else {
                vec![Mark::Bold]
            },
        )
    };
    let words = "some words ".repeat(8);
    for (kind, blocks) in [
        (
            "short lines",
            vec![paragraph(vec![text("a", vec![])]); 2_000],
        ),
        (
            "sentences",
            vec![paragraph(vec![text(&words, vec![])]); 2_000],
        ),
        (
            "bold letters",
            vec![paragraph((0..500).map(bold).collect()); 8],
        ),
        (
            "line breaks",
            vec![paragraph(vec![Inline::LineBreak; 500]); 8],
        ),
        (
            "one long text",
            vec![paragraph(vec![text(&"x".repeat(MIB), vec![])])],
        ),
    ] {
        for (what, taken, claimed) in done(&blocks) {
            println!("{kind}, {what}: {} of {} KiB", taken / KIB, claimed / KIB);
            assert!(
                taken <= claimed,
                "{kind}, {what}: {taken}, and not {claimed}"
            );
        }
    }
}

#[tokio::test]
async fn one_account_with_large_pages_keeps_nobody_waiting() -> Result<()> {
    let stage = Stage::new().await?;
    let state = &stage.state;
    let ana = whose(&stage.scope);
    let ben = (ana.0, UserId::generate());
    let large = state.collab().room_for_content().unwrap().all / 4;
    assert!(Collab::is_large(large));
    let first = claim(state, ana, large).await?;
    let second = claim(state, ana, large).now_or_never();
    assert!(second.is_none(), "two at once");
    let of_ben = claim(state, ben, large).now_or_never();
    let of_ben = of_ben.expect("he waits")?;
    // Small pages wait for nobody.
    let small = claim(state, ana, MIB).now_or_never();
    small.expect("a small one waits")?;
    // The claim ends with the last work that has it.
    let on_the_processor = first.clone();
    drop(first);
    assert!(claim(state, ana, large).now_or_never().is_none());
    drop(on_the_processor);
    claim(state, ana, large).now_or_never().unwrap()?;
    drop(of_ben);
    stage.close().await
}

/// Whoever waits for their share has nothing of the page meanwhile, however many wait: they get what is stored when it is
/// their turn, and not what was stored when they came.
#[tokio::test]
async fn a_page_is_read_when_there_is_memory_for_it_and_not_before() -> Result<()> {
    let stage = Stage::new().await?;
    let (state, ana) = (&stage.state, whose(&stage.scope));
    let page = Writing::begin(state, &stage.scope, stage.pages.root).await?;
    let long = paragraph(vec![text(&"many words ".repeat(MIB / 88), vec![])]);
    let written: Position = page.append(vec![long; 16]).await?.into();
    let id = stage.pages.root.0.to_string();
    let last = vec![Some(written.seq.get().to_string())];
    let settled = "SELECT snapshot_seq::text FROM page_doc WHERE page_id = $1::uuid";
    until_equal("the page is settled", &last, async || {
        stage.test_db.texts(settled, &[&id]).await
    })
    .await?;

    let first = claim(
        state,
        ana,
        state.collab().room_for_content().unwrap().all / 4,
    )
    .await?;
    let line = state.content_turns().large.line(ana.1);
    let access = state
        .db()
        .page_access(&stage.scope, stage.pages.root, AccessLevel::View);
    let access = access.await?;
    let meanwhile = async {
        // The claim that is there has a place in the line, and whoever waits has another.
        until_equal("somebody waits", &2, async || Ok(line.others())).await?;
        let short = serde_json::to_string(&[paragraph(vec![text("short", vec![])])])?;
        let instead = "UPDATE page_projection SET blocks = $2::jsonb WHERE page_id = $1::uuid";
        stage.test_db.run(instead, &[&id, &short]).await?;
        drop(first);
        anyhow::Ok(())
    };
    let (read, changed) = tokio::join!(stored::read(state, &access), meanwhile);
    changed?;
    let (content, _claim) = read?;
    assert_eq!(content.blocks.len(), 1);
    drop(page);
    stage.close().await
}

/// The same for somebody with a public link, who waits in the line of their network.
#[tokio::test]
async fn a_visitor_reads_a_page_when_there_is_memory_for_it_and_not_before() -> Result<()> {
    let stage = Stage::new().await?;
    let (state, root) = (&stage.state, stage.pages.root);
    let owner = stage.scope_of(&stage.world.a.owner).await?;
    let network = Network::nearest(Some([192, 0, 2, 7].into()));
    let store = async |blocks: Vec<Block>| {
        let store = "INSERT INTO page_projection (workspace_id, page_id, generation, seq, writer, projector_version, blocks, search_text)
                     SELECT workspace_id, id, 1, 1, id, 1, $2::jsonb, '' FROM pages WHERE id = $1::uuid
                     ON CONFLICT (workspace_id, page_id) DO UPDATE SET blocks = EXCLUDED.blocks";
        let blocks = serde_json::to_string(&blocks)?;
        stage
            .test_db
            .run(store, &[&root.0.to_string(), &blocks])
            .await
    };
    let long = paragraph(vec![text(&"many words ".repeat(MIB / 88), vec![])]);
    store(vec![long; 16]).await?;
    let secret = SecretHash::of(&PublicLinkSecret::from_bytes(&[7; 32]));
    let place = LinkPlace {
        workspace: owner.workspace_id(),
        link: PublicLinkId::generate(),
    };
    let settings = PublicLinkSettings {
        name: None,
        shows: PublicReach::Page,
        ends_at: None,
    };
    let address = NewAddress::new(place, secret, KeptAddress::ShownOnce);
    state
        .db()
        .create_public_link(&owner, root, &settings, &address)
        .await?;
    let visitor = state.db().visitor(&secret).await?;

    let large = state.collab().room_for_content().unwrap().all / 4;
    let first = claim_for_visitor(state, (owner.workspace_id(), network), large).await?;
    let line = state.content_turns().visits.line(network.largest());
    let meanwhile = async {
        until_equal("somebody waits", &2, async || Ok(line.others())).await?;
        store(vec![paragraph(vec![text("short", vec![])])]).await?;
        drop(first);
        anyhow::Ok(())
    };
    let (read, changed) = tokio::join!(for_visitor(state, &visitor, (network, root)), meanwhile);
    changed?;
    let (now, _claim) = read?.unwrap();
    assert_eq!(now.blocks().await?.len(), 1);
    stage.close().await
}

#[tokio::test]
async fn all_together_take_no_more_than_there_is_and_nobody_waits_for_ever() -> Result<()> {
    let stage = Stage::new().await?;
    let state = &stage.state;
    let all = state.collab().room_for_content().unwrap().all;
    let somebody = || (stage.scope.workspace_id(), UserId::generate());
    let mut claims = Vec::new();
    for _ in 0..4 {
        claims.push(claim(state, somebody(), all / 4 - MIB).await?);
    }
    tokio::time::pause();
    let began = Instant::now();
    let refused = claim(state, somebody(), all / 4).await;
    assert!(matches!(refused, Err(AppError::PageBusy)), "{refused:?}");
    assert!(began.elapsed() >= PATIENCE && began.elapsed() < 2 * PATIENCE);
    drop(claims);
    // A page from before there was a limit can be larger than all there is. It goes alone.
    let huge = claim(state, somebody(), 10 * all).await?;
    assert!(huge.covers(100 * all));
    assert!(claim(state, somebody(), 9 * MIB).now_or_never().is_none());
    tokio::time::resume();
    drop(huge);
    stage.close().await
}

#[tokio::test]
async fn copies_go_one_after_the_other_for_each_account() -> Result<()> {
    let stage = Stage::new().await?;
    let (state, ana) = (&stage.state, stage.scope.user_id());
    let first = copying(state, ana).await?;
    assert!(copying(state, ana).now_or_never().is_none());
    let of_ben = copying(state, UserId::generate()).now_or_never().unwrap()?;
    tokio::time::pause();
    let refused = copying(state, ana).await;
    assert!(matches!(refused, Err(AppError::PageBusy)));
    tokio::time::resume();
    drop((first, of_ben));
    stage.close().await
}

/// The bytes are not claimed while they come in, and a slow sender may take its time.
#[tokio::test]
async fn an_account_sends_one_large_text_at_a_time_and_keeps_nobody_else_from_it() -> Result<()> {
    let stage = Stage::new().await?;
    let (state, ana) = (&stage.state, stage.scope.user_id());
    let first = sending(state, ana).await?;
    assert!(sending(state, ana).now_or_never().is_none());
    sending(state, UserId::generate())
        .now_or_never()
        .expect("he waits")?;
    drop(first);
    sending(state, ana).now_or_never().expect("she waits")?;
    // Damaged pages are looked at one after the other, whoever asks.
    let first = recovering(state, ana).await?;
    assert!(
        recovering(state, UserId::generate())
            .now_or_never()
            .is_none()
    );
    drop(first);
    stage.close().await
}

/// It can still be read there, one large page after the other.
#[tokio::test]
async fn a_server_without_rooms_does_one_large_thing_at_a_time() -> Result<()> {
    let stage = Stage::new().await?;
    let state = AppState::new(stage.state.db().clone(), Config::for_tests());
    let somebody = || (stage.scope.workspace_id(), UserId::generate());
    let first = claim(&state, somebody(), 100 * MIB).await?;
    assert!(first.covers(500 * MIB));
    assert!(
        claim(&state, somebody(), 100 * MIB)
            .now_or_never()
            .is_none()
    );
    claim(&state, somebody(), MIB).now_or_never().unwrap()?;
    drop(first);
    stage.close().await
}
