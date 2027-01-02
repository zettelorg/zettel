//! Answers one question: asks the model, looks up what it wants to know, and asks again, until there is an answer
//! or a reason why there is none.
//!
//! Before every call the database is asked whether the question may go on, what may go along and where to
//! (`Db::go_on_with_ai_turn`), and nothing goes anywhere else. While the model writes it is asked again every few
//! seconds whether all of that still holds. Whatever happens, the question gets an end that says it.

use std::collections::BTreeSet;
use std::time::Duration;

use tokio::time::sleep;
use zettel_ai::chat::{Calls, Chat, End, Heard};
use zettel_ai::took::Meter;
use zettel_ai::{Address, Side};
use zettel_api::{AiQuestion, AiTurnFailure, Day, PageId};
use zettel_db::DbError;
use zettel_db::assistant::{
    AnswerText, Earlier, Ended, FOR_THE_ANSWER, GoOn, MaySend, Over, RunningTurn, StoredTurn,
    Tokens, TurnEnd,
};

use super::call::{Call, Unheard, took};
use super::course::Course;
use super::inside::ForPerson;
use super::live::{Live, Seat};
use super::look::Looking;
use super::talk::Talk;
use super::way::AiOn;
use crate::{AppState, Lane};

/// For one question from its beginning to its end, waiting for its turn included. The database takes one that is
/// older than `LONGEST_TURN` for lost.
const LONGEST: Duration = Duration::from_secs(12 * 60);
const _: () = assert!(LONGEST.as_secs() < zettel_db::assistant::LONGEST_TURN.as_secs());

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
    /// For whoever asked, and the same for the whole question.
    pub(super) today: Day,
}

/// Answers it, and stores how it ended.
pub(super) async fn answer(mut asked: Asked, seat: Seat<StoredTurn>) {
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
    async fn work(&mut self, live: &Live<StoredTurn>, used: &mut Tokens) -> WhyOver {
        let state = self.state.clone();
        let mut course = match Course::begin(&state, live, LONGEST).await {
            Ok(course) => course,
            Err(end) => return Some(end),
        };
        let side = Address::parse(self.turn.used().origin.as_str());
        let side = side.map_or(Side::Outside, |address| address.side());
        let mut talk = Talk::new(
            &self.question,
            self.today.into(),
            self.turn.context_tokens(),
            side,
        );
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
            let heard = self.ask(&mut course, &talk, &may, (live, &meter)).await;
            let took = took(&heard, &meter, sent);
            *used = used.and(took);
            let from_before = may.from_before().to_vec();
            self.settle(*may, took).await;
            let heard = match calls_in(heard) {
                Ok(heard) => heard,
                Err(over) => return over,
            };
            talk.writes_at_most(heard.most_tokens);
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
            let look_up = self.look_up(heard, &mut talk, (live, &from_before));
            if let Err(end) = course.unless_halted(look_up).await {
                return Some(end);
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
        course: &mut Course<'_>,
        talk: &Talk,
        may: &MaySend,
        (live, meter): (&Live<StoredTurn>, &Meter),
    ) -> Result<Heard, Unheard<WhyOver>> {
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
        let call = Call {
            assistant: self.state.assistant(),
            on: self.on,
            may,
            meter,
        };
        let look = async || match self.state.db().is_ai_turn_over(&self.turn).await? {
            None => Ok(None),
            Some(Over::End(end)) => Ok(Some(Some(end))),
            Some(Over::NotThere) => Ok(Some(None)),
        };
        course
            .ask(&call, &chat, |text| live.write(text), look)
            .await
    }

    async fn look_up(
        &mut self,
        heard: Heard,
        talk: &mut Talk,
        (live, from_before): (&Live<StoredTurn>, &[(u32, PageId)]),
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
                titles: &mut talk.titles,
                today: self.today,
            };
            results.push(looking.call(call).await);
            live.change(|turn| turn.looked_up = self.turn.looked_up().to_vec());
        }
        talk.add(heard.round, results, shown);
    }

    /// Tells whoever reads along which pages the answer that begins now can name.
    fn tell(&self, live: &Live<StoredTurn>, may: &MaySend) {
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
    /// `running` there until its person looks at it or asks the next one, or the server starts again.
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

/// What the model wants to look up, or how the question is over with what it has written.
fn calls_in(heard: Result<Heard, Unheard<WhyOver>>) -> Result<Heard, WhyOver> {
    let heard = heard.map_err(|unheard| match unheard {
        Unheard::Broke(why) => Some(failed(why)),
        Unheard::Over(over) => over,
    })?;
    match heard.end {
        End::Calls => Ok(heard),
        End::Done => Err(Some(TurnEnd::Done)),
        End::CutOff => Err(Some(TurnEnd::CutOff)),
        End::Declined => Err(Some(TurnEnd::Declined)),
    }
}

fn unknown(error: &DbError) -> TurnEnd {
    tracing::error!(%error, "a question to the assistant ends without the database");
    failed(AiTurnFailure::Other)
}
