use futures_util::stream;
use tokio::time::Instant;
use zettel_test_support::passes;

use super::*;

const SILENCE: Duration = Duration::from_secs(60);

/// In a time that passes only while everybody waits.
#[tokio::test(start_paused = true)]
async fn whoever_says_nothing_for_a_minute_is_gone_and_a_pong_is_enough_to_stay() {
    let begin = Instant::now();
    // Ten pongs, each almost too late, and then a frame.
    let pongs = stream::iter(0..=10).then(async |number| {
        passes(SILENCE - Duration::from_secs(1)).await;
        Ok(if number < 10 {
            Message::Pong(Bytes::new())
        } else {
            Message::Binary(Bytes::from_static(b"typed"))
        })
    });
    let mut client = Box::pin(pongs.chain(stream::pending()));
    let frame = next_frame(&mut client, SILENCE).await;
    assert_eq!(frame, Ok(Bytes::from_static(b"typed")));
    assert_eq!(begin.elapsed(), Duration::from_secs(11 * 59));
    let begin = Instant::now();
    assert_eq!(next_frame(&mut client, SILENCE).await, Err(End::Left));
    assert_eq!(begin.elapsed(), SILENCE);
}
