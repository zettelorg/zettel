//! Answers one question: asks the model, looks up what it wants to know, and asks again, until there is an answer
//! or a reason why there is none.
//!
//! Before every call the database is asked whether the question may go on, what may go along and where to
//! (`Db::go_on_with_ai_turn`), and nothing goes anywhere else. While the model writes it is asked again every few
//! seconds whether all of that still holds. Whatever happens, the question gets an end that says it.

use std::collections::BTreeSet;
use std::time::Duration;

use time::OffsetDateTime;
use tokio::time::{interval, sleep};
use zettel_ai::chat::{Calls, Chat, End, Heard, Used};
use zettel_ai::took::{Meter, Piece};
use zettel_ai::{Address, Broken, Endpoint, Side, Trouble};
use zettel_api::{AiQuestion, AiTurnFailure, PageId};
use zettel_db::DbError;
use zettel_db::assistant::{
    AnswerText, Destination, Earlier, Ended, FOR_THE_ANSWER, GoOn, MaySend, Over, RunningTurn,
    Tokens, TurnEnd,
};

use super::inside::ForPerson;
use super::live::{Live, Seat};
use super::look::Looking;
use super::talk::Talk;
use super::way::{AiOn, NoWay, Reason, to_provider};
use crate::{AppState, Lane};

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

/// Why there is no answer of a provider.
enum Unheard {
    Broke(AiTurnFailure),
    /// Nobody waited for its end.
    Over(WhyOver),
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
        tracing::info!(
            whose = limit.whose(),
            "a question to the assistant was over the limit of a day"
        );
    }
    // What a model would not answer is no answer, and of a server that stops nobody is told half of one.
    let text = match end {
        TurnEnd::Declined | TurnEnd::Interrupted => String::new(),
        TurnEnd::Done
        | TurnEnd::Stopped
        | TurnEnd::CutOff
        | TurnEnd::OverLimit { .. }
        | TurnEnd::Failed { .. } => live.now().text,
    };
    let cleaned = move || AnswerText::of(&text);
    let text = asked.state.cpu().run(Lane::Interactive, cleaned).await;
    // Only a server that stops has nobody for it, and stores no answer either.
    let text = text.unwrap_or_default();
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
            talk.close_if_enough();
            let may = match self.may_send(&mut talk).await {
                Ok(may) => may,
                Err(over) => return over,
            };
            talk.forget_with(may.gone());
            talk.rests_on(may.from_before().iter().map(|(_, page)| *page));
            self.tell(live, &may);
            let sent = talk.weight(may.earlier());
            let meter = Meter::default();
            let heard = tokio::select! {
                heard = self.ask(&talk, &may, (live, &meter)) => heard,
                end = &mut halted => Err(Unheard::Over(Some(end))),
            };
            let took = tokens(took(&heard, &meter, sent));
            *used = used.and(took);
            let from_before = may.from_before().to_vec();
            self.settle(*may, took).await;
            let heard = match heard {
                Ok(heard) => heard,
                Err(Unheard::Broke(why)) => return Some(failed(why)),
                Err(Unheard::Over(over)) => return over,
            };
            talk.writes_at_most(heard.most_tokens);
            match heard.end {
                End::Done => return Some(TurnEnd::Done),
                End::CutOff => return Some(TurnEnd::CutOff),
                End::Declined => return Some(TurnEnd::Declined),
                End::Calls => {}
            }
            // What a model says before it looks something up is not the answer, which begins anew.
            live.begin_anew();
            if talk.calls() == Calls::NotNow && talk.take_the_tools() {
                // It was told to call nothing, and does not hear. Without tools there is nothing to call.
                continue;
            }
            if talk.calls() == Calls::NotNow || heard.calls().is_empty() {
                // It calls what it does not have, or it wants something and does not say what.
                return Some(failed(AiTurnFailure::BadAnswer));
            }
            tokio::select! {
                () = self.look_up(heard, &mut talk, (live, &from_before)) => {}
                end = &mut halted => return Some(end),
            }
        }
    }

    /// Whether the model may be asked once more. If nothing is left of the day for a long answer after something was found,
    /// it is asked for a short one: what it has found is paid for, and would be lost.
    async fn may_send(&self, talk: &mut Talk) -> Result<Box<MaySend>, WhyOver> {
        let may = self.may_send_now(talk).await;
        let has_no_room = matches!(
            may,
            Err(Some(
                TurnEnd::OverLimit { .. }
                    | TurnEnd::Failed {
                        why: AiTurnFailure::LimitTooSmall
                    }
            ))
        );
        if has_no_room && talk.answer_briefly() {
            return self.may_send_now(talk).await;
        }
        may
    }

    async fn may_send_now(&self, talk: &Talk) -> Result<Box<MaySend>, WhyOver> {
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

    /// Asks the model once.
    async fn ask(
        &self,
        talk: &Talk,
        may: &MaySend,
        (live, meter): (&Live, &Meter),
    ) -> Result<Heard, Unheard> {
        let endpoint = self.endpoint(may).map_err(Unheard::Broke)?;
        let said = talk.said(may.earlier());
        let system = talk.system(may.earlier(), may.left_out());
        let chat = Chat {
            model: may.to().model().as_str(),
            system: Some(&system),
            said: &said,
            tools: talk.tools(),
            calls: talk.calls(),
            most_tokens: talk.most_written(),
        };
        let mut hear = |piece: Piece<'_>| {
            meter.hear(piece);
            if let Piece::Text(text) = piece {
                live.write(text);
            }
        };
        tokio::select! {
            heard = endpoint.chat(&chat, &mut hear) => {
                heard.map_err(|broken| Unheard::Broke(reason(&broken, may.to())))
            }
            over = self.is_over() => Err(Unheard::Over(over)),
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
        let mut shown = BTreeSet::new();
        for call in heard.calls() {
            let mut looking = Looking {
                db: self.state.db(),
                person: &self.person,
                workspace: self.turn.workspace_id(),
                turn: &mut self.turn,
                from_before,
                most,
                shown: &mut shown,
            };
            results.push(looking.call(call).await);
            live.change(|turn| turn.looked_up = self.turn.looked_up().to_vec());
        }
        talk.add(heard.round, results, shown);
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
        live.change(|turn| {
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

/// What a call took: what the provider says of it. If it broke off or was given up, it is what came of it, whether anybody
/// saw that or not. A call that the provider never began to answer took nothing, so whoever tries again and again while it is
/// away does not use up their day. Only of one that was given up before that nobody knows: the provider has it.
fn took(heard: &Result<Heard, Unheard>, meter: &Meter, sent: u32) -> Used {
    let sent_alone = Used {
        input: sent,
        ..Used::default()
    };
    match heard {
        Ok(heard) => heard.used.or(meter.took(sent)).unwrap_or(sent_alone),
        Err(Unheard::Broke(_)) => meter.took(sent).unwrap_or_default(),
        Err(Unheard::Over(_)) => meter.took(sent).unwrap_or(sent_alone),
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
