//! How long a page of 100 KB takes. It asserts nothing, because timings on shared machines flake.

use std::hint::black_box;
use std::time::{Duration, Instant};

use zettel_doc::engine::{AttrValue, DocEngine, Edit, OctoEngine};

use crate::documents::{apply, empty, insert, loaded};
use crate::peers::{Letters, Peer, Random};
use crate::plain_text::PlainText as _;

fn times(what: &str, mut run: impl FnMut() -> Duration) {
    let mut times: Vec<_> = (0..200).map(|_| run()).collect();
    times.sort_unstable();
    println!("{what}: median {:?}, p99 {:?}", times[100], times[197]);
}

fn timed<T>(run: impl FnOnce() -> T) -> Duration {
    let start = Instant::now();
    black_box(run());
    start.elapsed()
}

/// About 100 KB of text by many clients, so that it is as fragmented as a page that was worked on
/// for long.
fn page() -> OctoEngine {
    let mut random = Random::new(1);
    let mut letters = Letters::default();
    let mut page = empty(1);
    for client in 0..700 {
        let mut peer = Peer::new(1_000 + client);
        peer.receive(&page.diff(&[0]).unwrap());
        for _ in 0..60 {
            peer.edit(&mut random, &mut letters);
        }
        for update in peer.take() {
            let _ = apply(&mut page, &update);
        }
    }
    page
}

/// `cargo nextest run --release -p zettel-doc --run-ignored only --no-capture -E 'test(timing)'`
#[test]
#[ignore = "prints timings, checks nothing"]
fn timings() {
    let mut page = page();
    let text = page.tree().unwrap().plain_text().len();
    let snapshot = page.encode_snapshot().unwrap().into_bytes();
    println!("{text} bytes of text, {} bytes encoded", snapshot.len());

    times("load", || timed(|| loaded(Some(&snapshot), &[])));
    times("tree", || timed(|| page.tree()));
    times("encode_snapshot", || timed(|| page.encode_snapshot()));
    times("diff to nothing", || timed(|| page.diff(&[0])));

    let mut random = Random::new(2);
    let mut letters = Letters::default();
    let mut peer = Peer::new(5);
    peer.receive(&snapshot);
    times("apply_update, one change", || {
        let update = std::iter::repeat_with(|| peer.take_one(&mut random, &mut letters));
        let update = update.flatten().next().unwrap();
        timed(|| apply(&mut page, &update))
    });
    let mut indent = 0;
    times("edit, one attribute", || {
        indent += 1;
        let edit = Edit::SetAttribute {
            element: [0].into(),
            name: "indent".to_owned(),
            value: AttrValue::from(indent),
        };
        timed(|| page.edit(page.revision(), &edit))
    });
    times("edit, one block", || {
        timed(|| insert(&mut page, 0, vec![crate::documents::block("new").into()]))
    });
}
