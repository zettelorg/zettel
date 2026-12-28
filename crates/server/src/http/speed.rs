//! How fast the body of a request has to come, where one that is slow keeps something from others. How fast an answer
//! has to be taken is counted in the same way: see `haste.rs`.

use std::time::Duration;

use axum::body::BodyDataStream;
use bytes::Bytes;
use futures_util::StreamExt as _;
use tokio::time::{Instant, timeout};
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
impl From<Stopped> for AppError {
    fn from(stopped: Stopped) -> Self {
        Self::bad_request(format!("{stopped}, and nothing was changed"))
    }
}

/// How long somebody may take.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Patience {
    /// How long nothing may come.
    pub(crate) silence: Duration,
    /// How often it is looked at how much has come. A byte now and then is not silence, and does not help.
    pub(crate) window: Duration,
}

/// Takes in a body whose bytes have to come at [`LEAST_SPEED`]: that is half a line of 256 kbit/s. Only the time
/// counts for which the server waits for them, and not what it takes itself to do something with them.
#[derive(Debug)]
pub(crate) struct Speed {
    patience: Patience,
    waited: Duration,
    came: usize,
}

impl Speed {
    pub(crate) fn new(patience: Patience) -> Self {
        Self {
            patience,
            waited: Duration::ZERO,
            came: 0,
        }
    }

    /// Whatever comes next, or `None` at the end.
    pub(crate) async fn next(
        &mut self,
        body: &mut BodyDataStream,
    ) -> Result<Option<Bytes>, Stopped> {
        let asked = Instant::now();
        let received = timeout(self.patience.silence, body.next()).await;
        let received = received.map_err(|_elapsed| Stopped::TooSlow)?;
        let Some(bytes) = received.transpose().map_err(Stopped::Broken)? else {
            return Ok(None);
        };
        self.note(asked.elapsed(), bytes.len())?;
        Ok(Some(bytes))
    }

    /// How long it can still be waited for until it is looked at how much has come.
    pub(super) fn look_in(&self) -> Duration {
        self.patience.window.saturating_sub(self.waited)
    }

    pub(super) fn note(&mut self, waited: Duration, bytes: usize) -> Result<(), Stopped> {
        self.waited += waited;
        self.came += bytes;
        if self.waited < self.patience.window {
            return Ok(());
        }
        let least = self.patience.window.as_millis() * u128::from(LEAST_SPEED) / 1000;
        if (self.came as u128) < least {
            return Err(Stopped::TooSlow);
        }
        (self.waited, self.came) = (Duration::ZERO, 0);
        Ok(())
    }
}
