//! Help with a text that somebody has marked: one call to a model, which gets the text and says what it would be. Nothing
//! is looked up for it, and nothing of it is stored: it is in memory until whoever asked has it.
//!
//! It goes by the rules of a question to the assistant, in the same code: the database gives the go-ahead
//! ([`Db::go_on_with_text_help`](zettel_db::Db::go_on_with_text_help)) once there is a place for it, and says while the model writes whether it still holds.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use zettel_ai::chat::{Calls, Chat, End, Heard, Said};
use zettel_ai::took::Meter;
use zettel_api::{AiTurnFailure, Block, PageId, TextHelpId, TextHelpState};
use zettel_db::assistant::{FOR_THE_ANSWER, Helping, MaySend, TurnEnd};
use zettel_doc::markdown::{Masked, RewriteError};

use super::call::{Call, Unheard, took};
use super::course::Course;
use super::live::{Live, Seat, Written, without_half_a_mark};
use super::way::AiOn;
use super::wording::{BareFence, Wording, cleaned};
use crate::AppState;

/// From its beginning to its end, waiting for its turn included.
const LONGEST: Duration = Duration::from_secs(6 * 60);
/// How what the model writes is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReadAs {
    /// It is the marked text, changed.
    Changed,
    /// It is something of its own, to stand behind that.
    Beside,
}

/// A text that somebody has help with, as it was sent.
#[derive(Clone)]
pub(super) struct Source {
    pub(super) masked: Masked,
    pub(super) read_as: ReadAs,
    pub(super) fence: BareFence,
}

/// It is on somebody's page.
impl fmt::Debug for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Source({:?})", self.read_as)
    }
}

impl Source {
    /// What the model has written, as blocks. Reading it takes the processor a while.
    pub(super) fn read(&self, wrote: &str) -> Result<Vec<Block>, RewriteError> {
        let text = cleaned(wrote, self.masked.markdown(), self.fence);
        match self.read_as {
            ReadAs::Changed => self.masked.changed(text),
            ReadAs::Beside => self.masked.beside(text),
        }
    }
}

/// How far it has come, beside what the model has written.
#[derive(Debug, Clone)]
pub(super) struct Standing {
    pub(super) id: TextHelpId,
    pub(super) state: TextHelpState,
    pub(super) source: Arc<Source>,
}

impl Written for Standing {
    type Id = TextHelpId;
    type Of = PageId;
}

impl Standing {
    /// The text as it is suggested so far. While more comes nobody is shown half of a link, and what cannot be read yet
    /// is nothing yet.
    pub(super) fn blocks(&self, wrote: &str) -> Result<Vec<Block>, RewriteError> {
        match self.state {
            TextHelpState::Running => {
                let whole = without_half_a_link(without_half_a_mark(wrote));
                Ok(self.source.read(whole).unwrap_or_default())
            }
            // What a model would not do is no suggestion.
            TextHelpState::Declined => Ok(Vec::new()),
            TextHelpState::Done
            | TextHelpState::Stopped
            | TextHelpState::CutOff
            | TextHelpState::OverLimit { .. }
            | TextHelpState::Failed { .. } => self.source.read(wrote),
        }
    }
}

/// `text` without a link at its end whose address is still coming: `the [plan](https://li`.
fn without_half_a_link(text: &str) -> &str {
    let Some(open) = text.rfind('[') else {
        return text;
    };
    let rest = &text[open..];
    let is_whole = match rest.split_once(']') {
        Some((_, behind)) => {
            !behind.is_empty() && (!behind.starts_with('(') || behind.contains(')'))
        }
        None => rest.contains('\n'),
    };
    if is_whole { text } else { &text[..open] }
}

/// What somebody has asked for.
pub(super) struct Asked {
    pub(super) state: AppState,
    pub(super) on: AiOn,
    pub(super) wording: Wording,
    pub(super) most_tokens: u32,
    pub(super) helping: Helping,
}

/// Has the model write it, and keeps what came of it until whoever asked has read it, or does not ask any more.
pub(super) async fn help(asked: Asked, seat: Seat<Standing>) {
    let state = asked.state.clone();
    let live = &seat.live;
    let end = Box::pin(asked.work(live)).await;
    live.change(|standing| standing.state = end);
    tokio::select! {
        () = live.is_forgotten() => {}
        () = state.shutdown().cancelled() => {}
    }
}

impl Asked {
    async fn work(self, live: &Live<Standing>) -> TextHelpState {
        let mut course = match Course::begin(&self.state, live, LONGEST).await {
            Ok(course) => course,
            Err(end) => return state_of(end),
        };
        let db = self.state.db();
        let sent = self.wording.weight();
        let taking = sent.saturating_add(self.most_tokens.saturating_sub(FOR_THE_ANSWER));
        let may = match db.go_on_with_text_help(&self.helping, taking).await {
            Ok(Ok(may)) => may,
            Ok(Err(end)) => return state_of(end),
            Err(error) => {
                tracing::error!(%error, "help with a text ends without the database");
                return failed(AiTurnFailure::Other);
            }
        };
        let meter = Meter::default();
        let heard = self.ask(&mut course, &may, (live, &meter)).await;
        let took = took(&heard, &meter, sent);
        if let Err(error) = db.settle_ai_usage(*may, took).await {
            // What was taken beforehand stays counted, which is more.
            tracing::warn!(%error, "what help with a text took is not stored");
        }
        match heard {
            Err(Unheard::Over(end)) => state_of(end),
            Err(Unheard::Broke(why)) => failed(why),
            Ok(heard) => match heard.end {
                End::Done => TextHelpState::Done,
                End::CutOff => TextHelpState::CutOff,
                End::Declined => TextHelpState::Declined,
                // It has no tools.
                End::Calls => failed(AiTurnFailure::BadAnswer),
            },
        }
    }

    async fn ask(
        &self,
        course: &mut Course<'_>,
        may: &MaySend,
        (live, meter): (&Live<Standing>, &Meter),
    ) -> Result<Heard, Unheard<TurnEnd>> {
        let call = Call {
            assistant: self.state.assistant(),
            on: self.on,
            may,
            meter,
        };
        let chat = Chat {
            model: may.to().model().as_str(),
            system: Some(&self.wording.system),
            said: &[Said::Question(&self.wording.text)],
            tools: &[],
            calls: Calls::NotNow,
            most_tokens: self.most_tokens,
        };
        let look = || self.state.db().is_text_help_over(&self.helping);
        course
            .ask(&call, &chat, |text| live.write(text), look)
            .await
    }
}

const fn failed(why: AiTurnFailure) -> TextHelpState {
    TextHelpState::Failed { why }
}

fn state_of(end: TurnEnd) -> TextHelpState {
    match end {
        TurnEnd::Done => TextHelpState::Done,
        TurnEnd::Stopped => TextHelpState::Stopped,
        TurnEnd::CutOff => TextHelpState::CutOff,
        TurnEnd::Declined => TextHelpState::Declined,
        TurnEnd::OverLimit { resets_at, .. } => TextHelpState::OverLimit { resets_at },
        TurnEnd::Failed { why } => failed(why),
        // The server stops, and nothing of this is anywhere else.
        TurnEnd::Interrupted => failed(AiTurnFailure::Other),
    }
}

#[cfg(test)]
#[path = "help_tests.rs"]
mod tests;
