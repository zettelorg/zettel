//! How fast the body of a request has to come, where one that is slow keeps something from others. How fast an answer
//! has to be taken is the same rule, [`Pace`]: see `haste.rs`.

use std::time::Duration;

use axum::body::BodyDataStream;
use bytes::Bytes;
use futures_util::StreamExt as _;
use tokio::time::{Instant, timeout};
use zettel_api::ApiErrorCode;
use zettel_db::files::LEAST_SPEED;

use crate::app_error::AppError;

/// Why no more of a body comes.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Stopped {
    #[error("the request stopped coming in the middle")]
    Broken(#[source] axum::Error),
    #[error("the request came too slowly")]
    TooSlow,
}

/// For whoever has only to be told: they may send the same again.
///
/// It is no refusal. The name of a change is made of its whole body, so nobody could look whether the same request had
/// made it before, and this speaks for the one that did not come and for no other.
impl From<Stopped> for AppError {
    fn from(stopped: Stopped) -> Self {
        let message = match stopped {
            Stopped::Broken(_) => "this request stopped coming in the middle and changed nothing",
            Stopped::TooSlow => "this request came too slowly and changed nothing",
        };
        Self::refused(ApiErrorCode::Unavailable, message)
    }
}

/// How often it is looked at how much has come or gone, for whatever is large: a file that comes in, and an answer
/// that a visitor takes. A train may go through a tunnel meanwhile.
pub(crate) const WINDOW: Duration = Duration::from_secs(60);

/// How long somebody may take.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Patience {
    /// How long nothing may come.
    pub(crate) silence: Duration,
    /// How often it is looked at how much has come. A byte now and then is not silence, and does not help.
    pub(crate) window: Duration,
}

/// Bytes that have to come or go at [`LEAST_SPEED`]: that is half a line of 256 kbit/s. Only the time counts for which
/// the server waits for them, and not what it takes itself to do something with them. This is the rule in both
/// directions: for the body of a request ([`Speed`]) and for an answer that a visitor takes (`haste.rs`).
#[derive(Debug)]
pub(crate) struct Pace {
    window: Duration,
    waited: Duration,
    came: usize,
}

impl Pace {
    pub(crate) fn new(window: Duration) -> Self {
        Self {
            window,
            waited: Duration::ZERO,
            came: 0,
        }
    }

    /// How long it can still be waited for until it is looked at how much has come.
    pub(super) fn look_in(&self) -> Duration {
        self.window.saturating_sub(self.waited)
    }

    /// Notes that the server has waited so long, and that so many bytes came then.
    pub(super) fn note(&mut self, waited: Duration, bytes: usize) -> Result<(), Stopped> {
        self.waited += waited;
        self.came += bytes;
        if self.waited < self.window {
            return Ok(());
        }
        let least = self.window.as_millis() * u128::from(LEAST_SPEED) / 1000;
        if (self.came as u128) < least {
            return Err(Stopped::TooSlow);
        }
        (self.waited, self.came) = (Duration::ZERO, 0);
        Ok(())
    }
}

/// Takes in a body whose bytes have to come at the [`Pace`], and of which something has to come now and then.
#[derive(Debug)]
pub(crate) struct Speed {
    silence: Duration,
    pace: Pace,
}

impl Speed {
    pub(crate) fn new(patience: Patience) -> Self {
        Self {
            silence: patience.silence,
            pace: Pace::new(patience.window),
        }
    }

    /// Whatever comes next, or `None` at the end.
    pub(crate) async fn next(
        &mut self,
        body: &mut BodyDataStream,
    ) -> Result<Option<Bytes>, Stopped> {
        let asked = Instant::now();
        let received = timeout(self.silence, body.next()).await;
        let received = received.map_err(|_elapsed| Stopped::TooSlow)?;
        let Some(bytes) = received.transpose().map_err(Stopped::Broken)? else {
            return Ok(None);
        };
        self.pace.note(asked.elapsed(), bytes.len())?;
        Ok(Some(bytes))
    }
}
