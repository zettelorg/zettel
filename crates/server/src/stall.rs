//! A client that stops reading, or reads too slowly.

use std::io::{Error, ErrorKind, IoSlice, Result};
use std::pin::Pin;
use std::task::{Context, Poll, ready};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::{Instant, Sleep};
use zettel_server::Taking;

/// A connection that fails once nothing could be written to it for `limit`. Every byte that the client
/// takes begins the time anew, so a slow download goes on for as long as it moves. But while it has an answer that keeps
/// something from others, it has to be fast enough as well.
#[derive(Debug)]
pub(crate) struct StallLimit<S> {
    stream: S,
    limit: Duration,
    taking: Taking,
    /// While a write waits.
    waiting: Option<Waiting>,
}

#[derive(Debug)]
struct Waiting {
    /// When it has waited too long, however fast it was before.
    end: Instant,
    /// Up to when the time has been counted.
    counted: Instant,
    /// Until it has to be looked at.
    timer: Pin<Box<Sleep>>,
}

impl Waiting {
    fn new(limit: Duration, taking: &Taking) -> Self {
        let now = Instant::now();
        let end = now + limit;
        Self {
            end,
            counted: now,
            timer: Box::pin(tokio::time::sleep_until(look_at(end, now, taking))),
        }
    }

    /// The time that has not been counted yet.
    fn count(&mut self) -> Duration {
        let now = Instant::now();
        let waited = now - self.counted;
        self.counted = now;
        waited
    }
}

fn look_at(end: Instant, now: Instant, taking: &Taking) -> Instant {
    let look = taking.look_in().map(|wait| now + wait);
    look.map_or(end, |look| look.min(end))
}

fn timed_out(why: &'static str) -> Error {
    Error::new(ErrorKind::TimedOut, why)
}

fn too_slow() -> Error {
    timed_out("the client reads its answer too slowly")
}

impl<S> StallLimit<S> {
    pub(crate) fn new(stream: S, limit: Duration, taking: Taking) -> Self {
        Self {
            stream,
            limit,
            taking,
            waiting: None,
        }
    }

    /// Passes on how a write went, or fails if it has waited too long. `bytes` says how many were written.
    fn watch<T>(
        &mut self,
        cx: &mut Context<'_>,
        written: Poll<Result<T>>,
        bytes: impl Fn(&T) -> usize,
    ) -> Poll<Result<T>> {
        if let Poll::Ready(result) = written {
            let waited = self.waiting.take().map(|mut waiting| waiting.count());
            let bytes = result.as_ref().map_or(0, bytes);
            let is_fast_enough = (self.taking).is_fast_enough(waited.unwrap_or_default(), bytes);
            return Poll::Ready(if is_fast_enough {
                result
            } else {
                Err(too_slow())
            });
        }
        let (limit, taking) = (self.limit, &mut self.taking);
        let waiting = (self.waiting).get_or_insert_with(|| Waiting::new(limit, taking));
        loop {
            ready!(waiting.timer.as_mut().poll(cx));
            let is_fast_enough = taking.is_fast_enough(waiting.count(), 0);
            if waiting.counted >= waiting.end {
                return Poll::Ready(Err(timed_out("the client does not read its answer")));
            }
            if !is_fast_enough {
                return Poll::Ready(Err(too_slow()));
            }
            let next = look_at(waiting.end, waiting.counted, taking);
            waiting.timer.as_mut().reset(next);
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for StallLimit<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<Result<()>> {
        Pin::new(&mut self.stream).poll_read(cx, buffer)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for StallLimit<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<Result<usize>> {
        let written = Pin::new(&mut self.stream).poll_write(cx, bytes);
        self.watch(cx, written, |count| *count)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        parts: &[IoSlice<'_>],
    ) -> Poll<Result<usize>> {
        let written = Pin::new(&mut self.stream).poll_write_vectored(cx, parts);
        self.watch(cx, written, |count| *count)
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<()>> {
        let flushed = Pin::new(&mut self.stream).poll_flush(cx);
        self.watch(cx, flushed, |()| 0)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<()>> {
        let closed = Pin::new(&mut self.stream).poll_shutdown(cx);
        self.watch(cx, closed, |()| 0)
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _, duplex};
    use zettel_test_support::passes;

    use super::*;

    const IDLE: Duration = Duration::from_secs(30);
    const SLOW: Duration = Duration::from_secs(60);

    /// Writes 4 MiB to somebody who takes so many bytes each time and then does nothing for so many seconds. How many
    /// seconds the server goes on with it, and whether they get all of it.
    async fn written(bytes: usize, pause: u64, has_to_hurry: bool) -> (u64, bool) {
        let taking = Taking::new(SLOW);
        let haste = taking.haste();
        let _hurry = has_to_hurry.then(|| haste.hurry());
        let (server, mut client) = duplex(4096);
        let mut server = StallLimit::new(server, IDLE, taking);
        let begun = Instant::now();
        let reader = async {
            let mut part = vec![0; bytes];
            while client.read_exact(&mut part).await.is_ok() {
                passes(Duration::from_secs(pause)).await;
            }
        };
        let writer = async {
            let ended = server.write_all(&vec![0; 4 << 20]).await;
            drop(server);
            (begun.elapsed().as_secs(), ended.is_ok())
        };
        tokio::join!(writer, reader).0
    }

    #[tokio::test(start_paused = true)]
    async fn whoever_keeps_something_from_others_has_to_be_fast_enough() {
        // A byte now and then is enough for whoever keeps nothing from others.
        let (seconds, is_all) = written(4096, 1, false).await;
        assert!(is_all && seconds > 1000, "{seconds}");
        for (bytes, pause) in [(1, 20), (4096, 1), (15 << 10, 1)] {
            let (seconds, is_all) = written(bytes, pause, true).await;
            assert!(!is_all, "{bytes} each {pause} s");
            assert!((60..=90).contains(&seconds), "{seconds} s for {bytes}");
        }
        // The least speed, and one that is fast for a moment and then waits.
        for (bytes, pause) in [(17 << 10, 1), (500 << 10, 25)] {
            let (seconds, is_all) = written(bytes, pause, true).await;
            assert!(is_all, "closed after {seconds} s: {bytes} each {pause} s");
        }
        // Nobody may stop for that long.
        assert_eq!(written(1 << 20, 40, true).await, (30, false));
        assert_eq!(written(1 << 20, 40, false).await, (30, false));
    }

    /// The next answer on the same connection keeps nothing from others.
    #[tokio::test(start_paused = true)]
    async fn what_was_slow_before_does_not_count_later() {
        let taking = Taking::new(SLOW);
        let haste = taking.haste();
        let (server, mut client) = duplex(1);
        let mut server = StallLimit::new(server, IDLE, taking);
        for has_to_hurry in [true, false, false, true, false] {
            let _hurry = has_to_hurry.then(|| haste.hurry());
            let read = async {
                for _ in 0..2 {
                    passes(Duration::from_secs(20)).await;
                    client.read_u8().await.unwrap();
                }
            };
            let (written, ()) = tokio::join!(server.write_all(b"ab"), read);
            written.unwrap();
        }
    }
}
