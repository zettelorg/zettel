use futures_util::FutureExt as _;
use zettel_api::{BlockContent, Inline, Mark};
use zettel_collab::{StoredBody, fresh_document};
use zettel_doc::blocks::{Copies, Extent, copy_of, links, read, seed, seed_again};
use zettel_doc::engine::{ClientId, DocEngine as _, OctoEngine, weigh_document};
use zettel_doc::markdown::{Names, Rewrite, render, rewrite, weigh_markdown};
use zettel_doc::schema::engine_config;

use super::*;
use crate::collab::load;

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
                (Extent::between(&blocks, &new.blocks), blocks)
            }),
            of_json + weigh_markdown(&markdown),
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
async fn one_account_with_large_pages_keeps_nobody_waiting() {
    let memory = ContentMemory::default();
    let (ana, ben) = (UserId::generate(), UserId::generate());
    let large = FOR_LARGE / 4;
    let first = memory.claim(ana, large).await.unwrap();
    assert!(
        memory.claim(ana, large).now_or_never().is_none(),
        "two at once"
    );
    let of_ben = memory
        .claim(ben, large)
        .now_or_never()
        .expect("he waits")
        .unwrap();
    // Small pages wait for nobody.
    memory
        .claim(ana, SMALL)
        .now_or_never()
        .expect("a small one waits")
        .unwrap();
    // The claim ends with the last work that has it.
    let on_the_processor = first.clone();
    drop(first);
    assert!(memory.claim(ana, large).now_or_never().is_none());
    drop(on_the_processor);
    memory.claim(ana, large).now_or_never().unwrap().unwrap();
    drop(of_ben);
}

#[tokio::test(start_paused = true)]
async fn all_together_take_no_more_than_there_is_and_nobody_waits_for_ever() {
    let memory = ContentMemory::default();
    let mut claims = Vec::new();
    for _ in 0..4 {
        let claim = memory.claim(UserId::generate(), FOR_LARGE / 4);
        claims.push(claim.await.unwrap());
    }
    let began = tokio::time::Instant::now();
    let refused = memory.claim(UserId::generate(), FOR_LARGE / 4).await;
    assert!(matches!(refused, Err(AppError::PageBusy)), "{refused:?}");
    assert_eq!(began.elapsed(), PATIENCE);
    drop(claims);
    // A page from before there was a limit can be larger than all there is. It goes alone.
    let huge = memory
        .claim(UserId::generate(), 10 * FOR_LARGE)
        .await
        .unwrap();
    assert!(huge.covers(usize::MAX));
    assert!(
        memory
            .claim(UserId::generate(), 2 * SMALL)
            .now_or_never()
            .is_none()
    );
}

#[tokio::test(start_paused = true)]
async fn copies_go_one_after_the_other_for_each_account() {
    let memory = ContentMemory::default();
    let (ana, ben) = (UserId::generate(), UserId::generate());
    let first = memory.copying(ana).await.unwrap();
    assert!(memory.copying(ana).now_or_never().is_none());
    let of_ben = memory.copying(ben).now_or_never().unwrap().unwrap();
    assert!(matches!(memory.copying(ana).await, Err(AppError::PageBusy)));
    drop((first, of_ben));
}
