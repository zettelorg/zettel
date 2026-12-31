//! The way of everything that a model writes for somebody, a question or help with a text: it waits for a place, then it
//! gets its go-ahead, and while the model writes it is asked again and again whether that still holds.
//!
//! **A go-ahead is for this moment**, and waiting for a place can take minutes. So a call to a provider is made with a
//! [`Course`] alone, which only somebody has who does not wait any more, and whoever has one asks for the go-ahead then.

use std::pin::Pin;
use std::time::Duration;

use tokio::sync::SemaphorePermit;
use tokio::time::{interval, sleep};
use zettel_ai::chat::{Chat, Heard};
use zettel_api::AiTurnFailure;
use zettel_db::DbError;
use zettel_db::assistant::TurnEnd;

use super::call::{Call, Unheard};
use super::live::{Live, Written};
use crate::AppState;

/// How often it is asked while a model writes whether that may go on.
const LOOK_AGAIN: Duration = Duration::from_secs(5);

/// A place among those that are answered now, and what ends it from outside.
pub(super) struct Course<'a> {
    _place: SemaphorePermit<'a>,
    halted: Halted<'a>,
}

type Halted<'a> = Pin<Box<dyn Future<Output = TurnEnd> + Send + 'a>>;

impl<'a> Course<'a> {
    /// Waits for a place. It fails with why there is none: nobody wants it any more, the server stops, or it takes longer
    /// than `longest`, which counts from now to the end of everything that is asked in this course.
    pub(super) async fn begin<W: Written>(
        state: &'a AppState,
        live: &'a Live<W>,
        longest: Duration,
    ) -> Result<Self, TurnEnd> {
        let mut halted: Halted<'a> = Box::pin(async move {
            tokio::select! {
                () = live.is_not_wanted() => TurnEnd::Stopped,
                () = state.shutdown().cancelled() => TurnEnd::Interrupted,
                () = sleep(longest) => TurnEnd::Failed { why: AiTurnFailure::NotReached },
            }
        });
        let place = tokio::select! {
            place = state.assistant().places.acquire() => place,
            end = &mut halted => return Err(end),
        };
        let place = place.map_err(|_closed| TurnEnd::Interrupted)?;
        Ok(Self {
            _place: place,
            halted,
        })
    }

    /// Does something of it, unless it is ended before that is done.
    pub(super) async fn unless_halted<T>(
        &mut self,
        work: impl Future<Output = T>,
    ) -> Result<T, TurnEnd> {
        tokio::select! {
            done = work => Ok(done),
            end = &mut self.halted => Err(end),
        }
    }

    /// Asks the model. `write` gets the text as it comes. It is given up as soon as `look` says why it is over.
    pub(super) async fn ask<Why, Look>(
        &mut self,
        call: &Call<'_>,
        chat: &Chat<'_>,
        write: impl Fn(&str) + Send + Sync,
        look: impl Fn() -> Look + Send,
    ) -> Result<Heard, Unheard<Why>>
    where
        Why: From<TurnEnd>,
        Look: Future<Output = Result<Option<Why>, DbError>> + Send,
    {
        let over = async {
            tokio::select! {
                end = &mut self.halted => end.into(),
                why = when_over(look) => why,
            }
        };
        call.ask(chat, write, over).await
    }
}

/// Looks every few seconds, and returns as soon as it is over.
async fn when_over<Why, Look>(look: impl Fn() -> Look + Send) -> Why
where
    Look: Future<Output = Result<Option<Why>, DbError>> + Send,
{
    let mut again = interval(LOOK_AGAIN);
    // The first one is at once, and that was asked just now.
    again.tick().await;
    loop {
        again.tick().await;
        match look().await {
            Ok(None) => {}
            Ok(Some(why)) => return why,
            // The next call asks again, and so does the end.
            Err(error) => {
                tracing::warn!(%error, "nobody can say whether what a model writes may go on")
            }
        }
    }
}
