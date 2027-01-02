//! One call to a provider, whatever it is for: a question to the assistant, or help with a text. It goes where its
//! go-ahead says, ends when nobody may wait for it any more, and is counted by what it took.

use zettel_ai::chat::{Chat, Heard, Used};
use zettel_ai::took::{Meter, Piece};
use zettel_ai::{Broken, Endpoint, Trouble};
use zettel_api::AiTurnFailure;
use zettel_db::assistant::{Destination, MaySend, Tokens};

use super::Assistant;
use super::way::{AiOn, NoWay, Reason, to_provider};

/// Why there is no answer of a provider.
pub(super) enum Unheard<Why> {
    Broke(AiTurnFailure),
    /// Nobody waited for its end.
    Over(Why),
}

pub(super) struct Call<'a> {
    pub(super) assistant: &'a Assistant,
    pub(super) on: AiOn,
    pub(super) may: &'a MaySend,
    pub(super) meter: &'a Meter,
}

impl Call<'_> {
    /// Sends it. `write` gets the text as it comes, and the call is dropped as soon as `over` returns.
    pub(super) async fn ask<Why>(
        &self,
        chat: &Chat<'_>,
        write: impl Fn(&str) + Send + Sync,
        over: impl Future<Output = Why>,
    ) -> Result<Heard, Unheard<Why>> {
        let endpoint = self.endpoint().map_err(Unheard::Broke)?;
        let mut hear = |piece: Piece<'_>| {
            self.meter.hear(piece);
            if let Piece::Text(text) = piece {
                write(text);
            }
        };
        tokio::select! {
            heard = endpoint.chat(chat, &mut hear) => {
                heard.map_err(|broken| Unheard::Broke(reason(&broken, self.may.to())))
            }
            why = over => Err(Unheard::Over(why)),
        }
    }

    fn endpoint(&self) -> Result<Endpoint, AiTurnFailure> {
        let way = to_provider(
            self.assistant.vault.as_ref(),
            self.on,
            Reason::Question(self.may),
        );
        way.map_err(|why| match why {
            NoWay::KeyClosed => AiTurnFailure::KeyRefused,
            NoWay::NoAddress(_) => AiTurnFailure::NotReached,
            NoWay::Broken(broken) => reason(&broken, self.may.to()),
        })
    }
}

/// What a call took: what the provider says of it. If it broke off or was given up, it is what came of it, whether anybody
/// saw that or not. A call that the provider never began to answer took nothing, so whoever tries again and again while it is
/// away does not use up their day. Only of one that was given up before that nobody knows: the provider has it.
pub(super) fn took<Why>(heard: &Result<Heard, Unheard<Why>>, meter: &Meter, sent: u32) -> Tokens {
    let sent_alone = Used {
        input: sent,
        ..Used::default()
    };
    let used = match heard {
        Ok(heard) => heard.used.or(meter.took(sent)).unwrap_or(sent_alone),
        Err(Unheard::Broke(_)) => meter.took(sent).unwrap_or_default(),
        Err(Unheard::Over(_)) => meter.took(sent).unwrap_or(sent_alone),
    };
    Tokens {
        input: used.input,
        cached: used.cached,
        output: used.output,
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
