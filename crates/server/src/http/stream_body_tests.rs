use std::io;

use futures_util::{StreamExt as _, TryStreamExt as _};
use tokio::time::{Instant, timeout};

use sha2::{Digest as _, Sha256};
use zettel_db::files::Sha256Hash;
use zettel_doc::media::MediaType;
use zettel_test_support::passes;

use super::*;

const KIB: u64 = 1024;

fn content(size: usize) -> Vec<u8> {
    (0_u32..).flat_map(u32::to_le_bytes).take(size).collect()
}

/// A body that comes in parts of `size` bytes, each after `pause`.
fn body(content: &[u8], size: usize, pause: Duration) -> Body {
    let parts: Vec<Bytes> = content.chunks(size).map(Bytes::copy_from_slice).collect();
    Body::from_stream(stream::iter(parts).then(move |part| async move {
        if !pause.is_zero() {
            passes(pause).await;
        }
        io::Result::Ok(part)
    }))
}

/// The sizes of the pieces, and what was found out.
async fn take(
    body: Body,
    announced: impl Into<Announced>,
) -> Result<(Vec<usize>, Stored), BodyError> {
    let mut chunks = Chunks::new(body, announced, Cpu::with_cores(1));
    let pieces: Vec<Bytes> = chunks.pieces().try_collect().await?;
    let sizes = pieces.iter().map(Bytes::len).collect();
    let stored = chunks.stored()?;
    let hash = Sha256::digest(pieces.concat());
    assert_eq!(stored.sha256, Sha256Hash(hash.into()));
    Ok((sizes, stored))
}

#[tokio::test]
async fn pieces_have_one_size_however_the_body_comes() {
    let c = CHUNK_BYTES;
    for (size, expected) in [
        (0, vec![]),
        (1, vec![1]),
        (c - 1, vec![c - 1]),
        (c, vec![c]),
        (c + 1, vec![c, 1]),
        (2 * c, vec![c, c]),
        (2 * c + 5, vec![c, c, 5]),
    ] {
        let content = content(size);
        for part in [1000, c - 1, c, c + 1, 10 * c] {
            let body = body(&content, part, Duration::ZERO);
            let (sizes, stored) = take(body, size as u64).await.unwrap();
            assert_eq!(sizes, expected, "{size} in parts of {part}");
            let hash = Sha256::digest(&content);
            assert_eq!(stored.sha256, Sha256Hash(hash.into()));
            assert_eq!(stored.size, size as u64);
        }
    }
}

#[tokio::test]
async fn a_byte_at_a_time_is_enough_to_see_what_it_is() {
    let gif = b"GIF89a and so on";
    let (sizes, stored) = take(body(gif, 1, Duration::ZERO), 16).await.unwrap();
    assert_eq!((sizes, stored.media), (vec![16], MediaType::Gif));
    let (_, stored) = take(Body::empty(), 0).await.unwrap();
    assert_eq!(stored.media, MediaType::Unknown);
}

#[tokio::test]
async fn there_is_as_much_as_was_announced() {
    let c = CHUNK_BYTES;
    for (size, announced) in [
        (0, 1),
        (1, 0),
        (9, 10),
        (11, 10),
        (c, c + 1),
        (c + 1, c),
        (3 * c, c),
    ] {
        for part in [7, c + 3] {
            let sent = body(&content(size), part, Duration::ZERO);
            let failed = take(sent, announced as u64).await;
            assert!(
                matches!(failed, Err(BodyError::WrongSize)),
                "{size} for {announced}: {failed:?}"
            );
        }
    }
    // Whoever stops half-way knows nothing of the whole.
    let mut chunks = Chunks::new(Body::from(content(2 * c)), 2 * c as u64, Cpu::with_cores(1));
    let mut pieces = Box::pin(chunks.pieces());
    pieces.next().await.unwrap().unwrap();
    drop(pieces);
    assert!(matches!(chunks.stored(), Err(BodyError::WrongSize)));
}

/// As of a server that sends a file and does not say how long it is.
#[tokio::test]
async fn without_a_size_all_of_it_is_taken_up_to_its_end() {
    let c = CHUNK_BYTES;
    for (size, expected) in [
        (0, vec![]),
        (1, vec![1]),
        (c, vec![c]),
        (2 * c + 5, vec![c, c, 5]),
    ] {
        for part in [1000, c, 10 * c] {
            let body = body(&content(size), part, Duration::ZERO);
            let (sizes, stored) = take(body, Announced::Unknown).await.unwrap();
            assert_eq!(sizes, expected, "{size} in parts of {part}");
            assert_eq!(stored.size, size as u64);
        }
    }
    let parts = [
        Ok(Bytes::from_static(b"half")),
        Err(io::Error::other("gone")),
    ];
    let failed = take(Body::from_stream(stream::iter(parts)), Announced::Unknown).await;
    assert!(matches!(failed, Err(BodyError::Broken(_))), "{failed:?}");
    // Whoever stops half-way knows nothing of the whole.
    let mut chunks = Chunks::new(
        Body::from(content(2 * c)),
        Announced::Unknown,
        Cpu::with_cores(1),
    );
    let mut pieces = Box::pin(chunks.pieces());
    pieces.next().await.unwrap().unwrap();
    drop(pieces);
    assert!(matches!(chunks.stored(), Err(BodyError::WrongSize)));
}

#[tokio::test]
async fn a_client_that_goes_away_is_an_error_and_not_the_end() {
    let parts = [
        Ok(Bytes::from_static(b"half")),
        Err(io::Error::other("gone")),
    ];
    let failed = take(Body::from_stream(stream::iter(parts)), 8).await;
    assert!(matches!(failed, Err(BodyError::Broken(_))), "{failed:?}");
}

/// All of a body in parts of `size`, one every `pause`, with the clock moved instead of waiting.
async fn paced(total: u64, size: usize, pause: Duration) -> Result<Stored, BodyError> {
    let content = vec![0; usize::try_from(total).unwrap()];
    take(body(&content, size, pause), total)
        .await
        .map(|(_, stored)| stored)
}

#[tokio::test(start_paused = true)]
async fn whoever_is_slower_than_16_kib_a_second_is_let_go() {
    let second = Duration::from_secs(1);
    paced(2000 * KIB, 16 * 1024, second).await.unwrap();
    let began = Instant::now();
    let failed = paced(2000 * KIB, 15 * 1024, second).await;
    assert!(matches!(failed, Err(BodyError::TooSlow)), "{failed:?}");
    assert!(began.elapsed() <= PATIENCE.window + second);
    // A byte now and then is not silence, and does not help.
    let began = Instant::now();
    let failed = paced(100, 1, 29 * second).await;
    assert!(matches!(failed, Err(BodyError::TooSlow)), "{failed:?}");
    assert!(began.elapsed() < Duration::from_secs(90));
    // Something small may take a moment.
    paced(100, 50, 20 * second).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn silence_ends_it() {
    let first = stream::iter([io::Result::Ok(Bytes::from_static(b"half"))]);
    let began = Instant::now();
    let failed = take(Body::from_stream(first.chain(stream::pending())), 8).await;
    assert!(matches!(failed, Err(BodyError::TooSlow)), "{failed:?}");
    assert_eq!(began.elapsed().as_secs(), 30);
}

/// The time that the server needs to store a piece is not the fault of whoever sends it.
#[tokio::test(start_paused = true)]
async fn a_slow_store_does_not_count() {
    let content = content(8 * CHUNK_BYTES);
    let sent = body(&content, CHUNK_BYTES, Duration::from_secs(1));
    let mut chunks = Chunks::new(sent, content.len() as u64, Cpu::with_cores(1));
    let mut pieces = Box::pin(chunks.pieces());
    while let Some(piece) = pieces.next().await {
        piece.unwrap();
        passes(Duration::from_secs(300)).await;
    }
}

/// One of three videos on a line of one megabit, and one on a worse line.
#[tokio::test(start_paused = true)]
async fn a_large_file_on_a_slow_line_gets_there() {
    for (speed, seconds) in [(30, 1_366), (17, 2_410)] {
        let began = Instant::now();
        let second = Duration::from_secs(1);
        paced(40 * 1024 * KIB, speed * 1024, second).await.unwrap();
        assert_eq!(began.elapsed().as_secs(), seconds, "{speed}");
    }
}

/// They wait for their turn, and nobody asks for the pieces yet.
#[tokio::test(start_paused = true)]
async fn whoever_goes_away_is_noticed_before_the_first_piece_is_taken() {
    let content = content(CHUNK_BYTES + 5);
    let gone = [
        Ok(Bytes::from_static(b"half")),
        Err(io::Error::other("gone")),
    ];
    let gone = Body::from_stream(stream::iter(gone));
    let mut chunks = Chunks::new(gone, 100, Cpu::with_cores(1));
    assert!(matches!(chunks.breaks_off().await, BodyError::Broken(_)));

    // All others wait on, and nothing of what has come meanwhile is lost, whenever they are given up.
    let slow = body(&content, 30_000, Duration::from_secs(1));
    let mut chunks = Chunks::new(slow, content.len() as u64, Cpu::with_cores(1));
    for wait in [500, 1_700, 3_000, 9_000] {
        let waited = timeout(Duration::from_millis(wait), chunks.breaks_off()).await;
        assert!(waited.is_err(), "{waited:?}");
    }
    let pieces: Vec<Bytes> = chunks.pieces().try_collect().await.unwrap();
    assert_eq!(pieces.concat(), content);
    assert!(chunks.stored().is_ok());
}

#[test]
fn the_size_is_said_in_digits() {
    for (value, expected) in [
        (Some("0"), Some(0)),
        (Some("4294967296"), Some(4_294_967_296)),
        (Some("-1"), None),
        (Some("1, 2"), None),
        (Some("99999999999999999999"), None),
        (None, None),
    ] {
        let mut headers = HeaderMap::new();
        if let Some(value) = value {
            headers.insert(header::CONTENT_LENGTH, value.parse().unwrap());
        }
        assert_eq!(announced(&headers).ok(), expected, "{value:?}");
    }
}
