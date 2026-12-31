//! When to send a request again, and after how long.

use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header::{self, HeaderMap};
use tokio::time::{Instant, timeout};
use zettel_api::ApiErrorCode;

use super::error::is_open;
use super::{ClientError, Code, Loss, Refusal, Repeat, Reply};
use crate::output;

/// For all pauses between the tries of a request together.
const ALL_WAITING: Duration = Duration::from_secs(30);
/// The first pause. Each one after it is twice as long, up to the longest, and never shorter than the server asks for.
const FIRST_PAUSE: Duration = Duration::from_millis(500);
const LONGEST_PAUSE: Duration = Duration::from_secs(8);
/// A try with less time than this is not begun.
const SHORTEST_TRY: Duration = Duration::from_secs(10);
/// Before this pause a person at a terminal is told what takes so long, if they do not know yet.
const TOLD_AT: u32 = 3;

/// Who waits for the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Waits {
    /// Whoever started the command.
    Person,
    /// Whoever sends a file. How long that takes depends on the file, so no try of it has a limit.
    Upload,
    /// A program behind `ztl mcp`. Many of them give a call up after a minute, and never hear what became of it.
    AiClient,
}

impl Waits {
    /// How long all tries take together at most, but for the first one, which has the time that it always had. The
    /// server gives up on a request after half a minute, and there is time for another after that.
    fn total(self) -> Option<Duration> {
        match self {
            Self::Person => Some(Duration::from_secs(90)),
            Self::AiClient => Some(Duration::from_secs(50)),
            Self::Upload => None,
        }
    }
}

/// What there is to know about a request before it is sent.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Errand<'a> {
    pub(crate) repeat: Repeat,
    pub(crate) waits: Waits,
    /// Of the server, for messages.
    pub(crate) address: &'a str,
}

/// How a request ended.
#[derive(Debug)]
pub(crate) struct End<T> {
    pub(crate) last: Last<T>,
    pub(crate) earlier: Earlier,
}

/// What became of the last try.
#[derive(Debug)]
pub(crate) enum Last<T> {
    Answered(T),
    /// An answer without success.
    Refused(Reply),
    Failed(ClientError),
}

impl<T> Last<T> {
    /// Whether this try may have done what it asked for, and nobody says so.
    fn may_be_done(&self) -> bool {
        match self {
            Self::Answered(_) => false,
            Self::Refused(reply) => is_open(reply.status),
            Self::Failed(error) => error.may_be_done(),
        }
    }
}

/// What the tries before the last one may have done. An answer to the last one that does not say what became of
/// those is no answer about the change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Earlier {
    Nothing,
    /// The change that all of them ask for.
    Perhaps,
}

/// Asks until there is an answer, as often as asking again can help. What `once` gives is the answer, or
/// inside of it the one that refuses. This is the only place where anything is sent a second time.
pub(crate) async fn patiently<T, F>(errand: Errand<'_>, mut once: impl FnMut() -> F) -> End<T>
where
    F: Future<Output = Result<Result<T, Reply>, ClientError>>,
{
    let mut patience = Patience::new(errand);
    loop {
        let tried = match patience.left() {
            None => once().await,
            Some(left) => {
                let tried = timeout(left, once()).await;
                tried.unwrap_or_else(|_elapsed| Err(ClientError::too_late(errand.address)))
            }
        };
        let last = match tried {
            Ok(Ok(answer)) => Last::Answered(answer),
            Ok(Err(reply)) => Last::Refused(reply),
            Err(error) => Last::Failed(error),
        };
        let Some(pause) = patience.after(&last) else {
            let earlier = patience.earlier;
            return End { last, earlier };
        };
        if let Some(remark) = patience.remark() {
            output::remark(&remark);
        }
        tokio::time::sleep(pause).await;
    }
}

/// How long the server asks to wait.
fn asked(headers: &HeaderMap) -> Option<Duration> {
    let seconds = headers.get(header::RETRY_AFTER)?;
    let seconds = seconds.to_str().ok()?.trim().parse().ok()?;
    Some(Duration::from_secs(seconds))
}

/// What became of a try, as far as the next one depends on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Trouble {
    /// It was refused for coming too fast, or because a page is busy or a file has not come yet, and did nothing.
    TooFast,
    /// Zettel says that it cannot answer now or does not know, something in between does not reach it, or the
    /// connection broke on the way.
    Unclear,
    NoConnection,
    /// Asking again would bring the same, or this is the answer.
    Final,
}

impl Trouble {
    fn of<T>(last: &Last<T>) -> Self {
        match last {
            Last::Answered(_) => Self::Final,
            Last::Refused(reply) => Self::of_reply(reply),
            Last::Failed(error) => match error.loss() {
                Some(Loss::Broke) => Self::Unclear,
                Some(Loss::NoConnection) => Self::NoConnection,
                Some(Loss::NotSent | Loss::TookTooLong) | None => Self::Final,
            },
        }
    }

    fn of_reply(reply: &Reply) -> Self {
        let code = Refusal::read(reply.status, &reply.body).map(|refusal| refusal.code);
        let unclear = [ApiErrorCode::Unavailable, ApiErrorCode::OutcomeUnknown].map(Code::Known);
        match (reply.status, code) {
            (_, Some(code)) if unclear.contains(&code) => Self::Unclear,
            (StatusCode::TOO_MANY_REQUESTS, _) => Self::TooFast,
            (
                StatusCode::BAD_GATEWAY
                | StatusCode::SERVICE_UNAVAILABLE
                | StatusCode::GATEWAY_TIMEOUT,
                None,
            ) => Self::Unclear,
            _ => Self::Final,
        }
    }
}

/// What the person at the terminal was told so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Told {
    Nothing,
    ThatItGoesOn,
    ThatItMayBeDone,
}

#[derive(Debug)]
struct Patience {
    repeat: Repeat,
    total: Option<Duration>,
    began: Instant,
    repeats: u32,
    waited: Duration,
    earlier: Earlier,
    told: Told,
}

impl Patience {
    fn new(errand: Errand<'_>) -> Self {
        Self {
            repeat: errand.repeat,
            total: errand.waits.total(),
            began: Instant::now(),
            repeats: 0,
            waited: Duration::ZERO,
            earlier: Earlier::Nothing,
            told: Told::Nothing,
        }
    }

    /// How long the next try may take. `None` if that has no limit, as for the first one.
    fn left(&self) -> Option<Duration> {
        let total = self.total.filter(|_| self.repeats > 0);
        total.map(|total| total.saturating_sub(self.began.elapsed()))
    }

    /// The pause before the next try. `None`: this was the last one.
    fn after<T>(&mut self, last: &Last<T>) -> Option<Duration> {
        let asked = match last {
            Last::Refused(reply) => asked(&reply.headers),
            Last::Answered(_) | Last::Failed(_) => None,
        };
        let may_help = self.may_help(Trouble::of(last));
        let pause = may_help.then(|| self.pause(asked)).flatten()?;
        // What a request that only reads has done does not matter.
        if last.may_be_done() && self.repeat != Repeat::Reads {
            self.earlier = Earlier::Perhaps;
        }
        Some(pause)
    }

    fn may_help(&self, trouble: Trouble) -> bool {
        match (trouble, self.repeat) {
            (Trouble::TooFast, _) => true,
            (Trouble::Final, _) | (_, Repeat::Never(_)) => false,
            (Trouble::Unclear, Repeat::Reads | Repeat::Named(_)) => true,
            // A server that is not there at the first try is likely the wrong one. One that was there comes back.
            (Trouble::NoConnection, Repeat::Reads | Repeat::Named(_)) => self.repeats > 0,
        }
    }

    fn pause(&mut self, asked: Option<Duration>) -> Option<Duration> {
        let own = FIRST_PAUSE * 2_u32.saturating_pow(self.repeats.min(8));
        let pause = own.min(LONGEST_PAUSE).max(asked.unwrap_or_default());
        let waited = self.waited.checked_add(pause)?;
        let next = self.began.elapsed().checked_add(pause)?;
        let is_too_late = self
            .total
            .is_some_and(|total| next.saturating_add(SHORTEST_TRY) > total);
        if waited > ALL_WAITING || is_too_late {
            return None;
        }
        self.repeats += 1;
        self.waited = waited;
        Some(pause)
    }

    /// What to say now to somebody who sits there. That a change may be done they hear before the first pause: they
    /// can end this at any moment, and would hear it from nobody then.
    fn remark(&mut self) -> Option<String> {
        let again = self.total.map_or_else(
            || "Trying again".to_owned(),
            |total| format!("Trying again for up to {} seconds", total.as_secs()),
        );
        match (self.earlier, self.told) {
            (Earlier::Perhaps, Told::Nothing | Told::ThatItGoesOn) => {
                self.told = Told::ThatItMayBeDone;
                Some(format!(
                    "ztl: no answer yet, and it may have been done. {again}: if \
                     you end that with Ctrl-C, look before you repeat it."
                ))
            }
            (Earlier::Nothing, Told::Nothing) if self.repeats == TOLD_AT => {
                self.told = Told::ThatItGoesOn;
                Some(format!("ztl: no answer yet. {again}. Ctrl-C ends that."))
            }
            (Earlier::Nothing | Earlier::Perhaps, _) => None,
        }
    }
}

#[cfg(test)]
#[path = "patience_tests.rs"]
mod tests;
