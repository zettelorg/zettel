//! Answers one question: asks the model, looks up what it wants to know, and asks again, until there is an answer
//! or a reason why there is none.
//!
//! Before every call the database is asked whether the question may go on, what may go along and where to
//! (`Db::go_on_with_ai_turn`), and nothing goes anywhere else. While the model writes it is asked again every few
//! seconds whether all of that still holds. Whatever happens, the question gets an end that says it.

use std::time::Duration;

use time::OffsetDateTime;
use tokio::time::{interval, sleep};
use zettel_ai::chat::{Calls, Chat, End, Heard, Used};
use zettel_ai::{Address, Broken, Endpoint, Side, Trouble};
use zettel_api::{AiQuestion, AiTurnFailure, PageId};
use zettel_db::DbError;
use zettel_db::assistant::{
    AnswerText, Destination, Earlier, Ended, FOR_THE_ANSWER, GoOn, Limit, MaySend, Over,
    RunningTurn, Tokens, TurnEnd,
};

use super::inside::ForPerson;
use super::live::{Live, Seat};
use super::look::Looking;
use super::talk::Talk;
use super::way::{AiOn, NoWay, Reason, to_provider};
use crate::AppState;

/// For one question from its beginning to its end, waiting for its turn included. The database takes one that is
/// older than `LONGEST_TURN` for lost.
const LONGEST: Duration = Duration::from_secs(12 * 60);
const _: () = assert!(LONGEST.as_secs() < zettel_db::assistant::LONGEST_TURN.as_secs());

/// How often it is asked while a model writes whether the question may still be answered.
const LOOK_AGAIN: Duration = Duration::from_secs(5);

/// How often the end of a question is stored if the database does not take it, and how long after each other.
const TRIES: u32 = 5;
const BETWEEN_TRIES: Duration = Duration::from_secs(2);

/// Why a question is over, or `None` if nobody asks for it any more because its conversation is gone.
type WhyOver = Option<TurnEnd>;

const fn failed(why: AiTurnFailure) -> TurnEnd {
    TurnEnd::Failed { why }
}

/// A question with all that it takes to answer it.
pub(super) struct Asked {
    pub(super) state: AppState,
    pub(super) on: AiOn,
    pub(super) person: ForPerson,
    pub(super) question: AiQuestion,
    pub(super) turn: RunningTurn,
}

/// Answers it, and stores how it ended.
pub(super) async fn answer(mut asked: Asked, seat: Seat) {
    let live = &seat.live;
    let mut used = Tokens::default();
    let end = asked.work(live, &mut used).await;
    let Some(end) = end else {
        return;
    };
    if let TurnEnd::OverLimit { limit, .. } = end {
        let whose = match limit {
            Limit::Person => "a member",
            Limit::Workspace => "a workspace",
        };
        tracing::info!(
            whose,
            "a question to the assistant was over the limit of a day"
        );
    }
    let (text, _) = live.now();
    // What a model would not answer is no answer, and of a server that stops nobody is told half of one.
    let text = match end {
        TurnEnd::Declined | TurnEnd::Interrupted => AnswerText::default(),
        TurnEnd::Done
        | TurnEnd::Stopped
        | TurnEnd::CutOff
        | TurnEnd::OverLimit { .. }
        | TurnEnd::Failed { .. } => text.answer,
    };
    asked.store(end, &text, used).await;
}

impl Asked {
    /// Asks until it is over.
    async fn work(&mut self, live: &Live, used: &mut Tokens) -> WhyOver {
        let state = self.state.clone();
        let halted = async {
            tokio::select! {
                () = live.is_not_wanted() => TurnEnd::Stopped,
                () = state.shutdown().cancelled() => TurnEnd::Interrupted,
                () = sleep(LONGEST) => failed(AiTurnFailure::NotReached),
            }
        };
        let mut halted = std::pin::pin!(halted);
        let place = tokio::select! {
            place = state.assistant().places.acquire() => place,
            end = &mut halted => return Some(end),
        };
        let Ok(_place) = place else {
            return Some(TurnEnd::Interrupted);
        };
        let side = Address::parse(self.turn.used().origin.as_str());
        let side = side.map_or(Side::Outside, |address| address.side());
        let today = OffsetDateTime::now_utc().date();
        let mut talk = Talk::new(&self.question, today, self.turn.context_tokens(), side);
        loop {
            let may = match self.may_send(&talk).await {
                Ok(may) => may,
                Err(over) => return over,
            };
            talk.forget_with(may.gone());
            self.tell(live, &may);
            let sent = talk.weight(may.earlier());
            let (heard, took) = tokio::select! {
                heard = self.ask(&talk, &may, live) => heard,
                end = &mut halted => (Err(Some(end)), None),
            };
            // Nobody has said what a call took that was given up, so it is what it seems to have been.
            let took = took.unwrap_or_else(|| guessed(sent, live));
            *used = used.and(took);
            let from_before = may.from_before().to_vec();
            self.settle(*may, took).await;
            let heard = match heard {
                Ok(heard) => heard,
                Err(over) => return over,
            };
            match heard.end {
                End::Done => return Some(TurnEnd::Done),
                End::CutOff => return Some(TurnEnd::CutOff),
                End::Declined => return Some(TurnEnd::Declined),
                End::Calls => {}
            }
            // What a model says before it looks something up is not the answer, which begins anew.
            live.change(|_, text| text.clear());
            if talk.calls() == Calls::NotNow || heard.calls().is_empty() {
                // It was told to call nothing and does not hear, or it wants something and does not say what.
                return Some(failed(AiTurnFailure::BadAnswer));
            }
            tokio::select! {
                () = self.look_up(heard, &mut talk, (live, &from_before)) => {}
                end = &mut halted => return Some(end),
            }
        }
    }

    /// Whether the model may be asked once more.
    async fn may_send(&self, talk: &Talk) -> Result<Box<MaySend>, WhyOver> {
        let db = self.state.db();
        // All that the answer may be is taken beforehand, and not what one usually is: so questions at the same
        // moment pass no limit together, however long the answers get.
        let most = talk.most_written().saturating_sub(FOR_THE_ANSWER);
        let taking = |earlier: &[Earlier]| talk.weight(earlier).saturating_add(most);
        match db.go_on_with_ai_turn(&self.turn, taking).await {
            Ok(GoOn::Send(may)) => Ok(may),
            Ok(GoOn::End(end)) => Err(Some(end)),
            Ok(GoOn::NotThere) => Err(None),
            Err(error) => Err(Some(unknown(&error))),
        }
    }

    /// Asks the model once, and says what that took if the provider did.
    async fn ask(
        &self,
        talk: &Talk,
        may: &MaySend,
        live: &Live,
    ) -> (Result<Heard, WhyOver>, Option<Tokens>) {
        let endpoint = match self.endpoint(may) {
            Ok(endpoint) => endpoint,
            Err(why) => return (Err(Some(failed(why))), Some(Tokens::default())),
        };
        let said = talk.said(may.earlier());
        let chat = Chat {
            model: may.to().model().as_str(),
            system: Some(talk.system()),
            said: &said,
            tools: talk.tools(),
            calls: talk.calls(),
            most_tokens: talk.most_written(),
        };
        let mut hear = |piece: &str| live.change(|_, text| text.push_str(piece));
        tokio::select! {
            heard = endpoint.chat(&chat, &mut hear) => match heard {
                Ok(heard) => {
                    let used = heard.used.map(tokens);
                    (Ok(heard), used)
                }
                Err(broken) => {
                    let took = broke(&broken, live);
                    (Err(Some(failed(reason(&broken, may.to())))), took)
                }
            },
            over = self.is_over() => (Err(over), None),
        }
    }

    fn endpoint(&self, may: &MaySend) -> Result<Endpoint, AiTurnFailure> {
        let way = to_provider(self.state.assistant(), self.on, Reason::Question(may));
        way.map_err(|why| match why {
            NoWay::KeyClosed => AiTurnFailure::KeyRefused,
            NoWay::NoAddress(_) => AiTurnFailure::NotReached,
            NoWay::Broken(broken) => reason(&broken, may.to()),
        })
    }

    /// Returns as soon as the question may not be answered any more.
    async fn is_over(&self) -> WhyOver {
        let mut again = interval(LOOK_AGAIN);
        // The first one is at once, and that was asked just now.
        again.tick().await;
        loop {
            again.tick().await;
            match self.state.db().is_ai_turn_over(&self.turn).await {
                Ok(None) => {}
                Ok(Some(Over::End(end))) => return Some(end),
                Ok(Some(Over::NotThere)) => return None,
                // The next call asks again, and so does the end.
                Err(error) => tracing::warn!(%error, "nobody can say whether a question may go on"),
            }
        }
    }

    async fn look_up(
        &mut self,
        heard: Heard,
        talk: &mut Talk,
        (live, from_before): (&Live, &[(u32, PageId)]),
    ) {
        let mut results = Vec::with_capacity(heard.calls().len());
        let most = talk.room_of_each(heard.calls().len());
        for call in heard.calls() {
            let mut looking = Looking {
                person: &self.person,
                workspace: self.turn.workspace_id(),
                turn: &mut self.turn,
                from_before,
                most,
            };
            results.push(looking.call(call).await);
            live.change(|shown, _| shown.looked_up = self.turn.looked_up().to_vec());
        }
        talk.add(heard.round, results);
    }

    /// Tells whoever reads along which pages the answer that begins now can name.
    fn tell(&self, live: &Live, may: &MaySend) {
        let mut sources = self.turn.numbered();
        let own = self.turn.given();
        let before = may.from_before().iter();
        let before: Vec<_> = before
            .filter(|(_, page)| !own.contains(page))
            .copied()
            .collect();
        sources.extend(&before);
        sources.sort_unstable_by_key(|(number, _)| *number);
        live.change(|turn, _| {
            turn.sources = sources;
            turn.from_before = before.into_iter().map(|(_, page)| page).collect();
        });
    }

    async fn settle(&self, may: MaySend, took: Tokens) {
        if let Err(error) = self.state.db().settle_ai_usage(may, took).await {
            // What the call has taken beforehand stays counted, which is more.
            tracing::warn!(%error, "what a question to the assistant took is not stored");
        }
    }

    /// Stores the end of it, however often that takes. If the database is gone for longer, the question is
    /// `running` there until the server starts again, or its person stops it.
    async fn store(&self, end: TurnEnd, text: &AnswerText, used: Tokens) {
        let db = self.state.db();
        for _ in 0..TRIES {
            let ended = match db.end_ai_turn(&self.turn, end, text, used).await {
                // Something in it cannot be stored, and never can.
                Err(DbError::Constraint { .. } | DbError::Internal(_)) => {
                    db.fail_ai_turn(&self.turn).await
                }
                ended => ended,
            };
            match ended {
                Ok(Ended::Stored | Ended::NotThere) => return,
                Err(error) => {
                    tracing::warn!(%error, "the end of a question to the assistant is not stored yet")
                }
            }
            if self.state.shutdown().is_cancelled() {
                break;
            }
            sleep(BETWEEN_TRIES).await;
        }
        tracing::error!("the end of a question to the assistant is not stored");
    }
}

fn unknown(error: &DbError) -> TurnEnd {
    tracing::error!(%error, "a question to the assistant ends without the database");
    failed(AiTurnFailure::Other)
}

fn tokens(used: Used) -> Tokens {
    Tokens {
        input: used.input,
        cached: used.cached,
        output: used.output,
    }
}

/// What a call took of which nobody knows it: what it sent, and what has come of the answer.
fn guessed(sent: u32, live: &Live) -> Tokens {
    let (turn, _) = live.now();
    Tokens {
        input: sent,
        cached: 0,
        output: u32::try_from(turn.answer.as_str().len() / 3).unwrap_or(u32::MAX),
    }
}

/// What a call took that failed: nothing, if the provider never began to answer. Whoever tries again and again
/// while it is away must not use up their day.
fn broke(broken: &Broken, live: &Live) -> Option<Tokens> {
    let (turn, _) = live.now();
    match broken.trouble {
        Trouble::NotReached | Trouble::BadAnswer if !turn.answer.as_str().is_empty() => None,
        Trouble::NotReached
        | Trouble::BadAnswer
        | Trouble::AddressNotAllowed
        | Trouble::LeadsOutside
        | Trouble::KeyRefused
        | Trouble::NoCredit
        | Trouble::Busy
        | Trouble::ModelUnknown
        | Trouble::TooLong
        | Trouble::Refused => Some(Tokens::default()),
    }
}

/// The reason for whoever asked. The words of the provider go into no log and to nobody: an admin of the server gets
/// them when they check the connection.
fn reason(broken: &Broken, to: &Destination) -> AiTurnFailure {
    let trouble = broken.trouble;
    tracing::warn!(connection = %to.connection().0, ?trouble, "a provider did not answer a question");
    match trouble {
        Trouble::NotReached | Trouble::AddressNotAllowed | Trouble::LeadsOutside => {
            AiTurnFailure::NotReached
        }
        Trouble::KeyRefused => AiTurnFailure::KeyRefused,
        Trouble::NoCredit => AiTurnFailure::NoCredit,
        Trouble::Busy => AiTurnFailure::Busy,
        Trouble::ModelUnknown => AiTurnFailure::ModelUnknown,
        Trouble::TooLong => AiTurnFailure::TooLong,
        Trouble::BadAnswer => AiTurnFailure::BadAnswer,
        Trouble::Refused => AiTurnFailure::Other,
    }
}
