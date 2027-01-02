//! One connection to one provider.

use std::time::Duration;

use tokio::time::timeout;

use crate::answer::{Answer, MOST_TOKENS, Question, TOOL};
use crate::chat::{Calls, Chat, Heard, Said};
use crate::claude::Claude;
use crate::compatible::Compatible;
use crate::fewer;
use crate::took::Piece;
use crate::{Address, Broken, ProviderKey, Trouble};

/// For one answer from beginning to end. A model on somebody's own machine may have to be loaded first.
const WHOLE_ANSWER: Duration = Duration::from_secs(180);
/// How long a model that writes may say nothing, before it is given up.
pub(crate) const SILENCE: Duration = Duration::from_secs(120);
/// For a whole answer in a conversation, which is longer than one of a check.
const WHOLE_CHAT: Duration = Duration::from_secs(8 * 60);
/// For the list of models.
const LIST: Duration = Duration::from_secs(30);
/// How many models of a list are kept.
const MOST_MODELS: usize = 2_000;

/// How a provider is spoken to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    /// The Messages API of Anthropic.
    Claude,
    /// Chat completions as `OpenAI` has them, which nearly every other provider and every program for models at home
    /// understands.
    Compatible,
}

/// A model that a provider says it has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundModel {
    pub name: String,
    /// How much it reads at once, in tokens. Few say it.
    pub context_tokens: Option<u32>,
    /// Whether every model there can use tools.
    pub uses_tools: bool,
}

/// The way to a provider, with what proves who pays.
#[derive(Debug)]
pub struct Endpoint(Spoken);

#[derive(Debug)]
enum Spoken {
    Claude(Claude),
    Compatible(Compatible),
}

impl Endpoint {
    /// Sends nothing yet.
    ///
    /// # Errors
    ///
    /// [`Trouble::KeyRefused`] for a key that cannot be sent at all.
    pub fn new(
        protocol: Protocol,
        address: &Address,
        key: Option<ProviderKey>,
    ) -> Result<Self, Broken> {
        Ok(Self(match protocol {
            Protocol::Claude => Spoken::Claude(Claude::new(address, key)?),
            Protocol::Compatible => Spoken::Compatible(Compatible::new(address, key)?),
        }))
    }

    #[must_use]
    pub fn protocol(&self) -> Protocol {
        match self.0 {
            Spoken::Claude(_) => Protocol::Claude,
            Spoken::Compatible(_) => Protocol::Compatible,
        }
    }

    /// The models that the provider says it has, by name.
    ///
    /// # Errors
    ///
    /// Fails if the provider does not answer with a list.
    pub async fn models(&self) -> Result<Vec<FoundModel>, Broken> {
        let asked = async {
            match &self.0 {
                Spoken::Claude(claude) => claude.models().await,
                Spoken::Compatible(compatible) => compatible.models().await,
            }
        };
        let mut models = in_time(LIST, asked).await?;
        models.retain(|model| !model.name.is_empty());
        models.sort_by(|one, other| one.name.cmp(&other.name));
        models.dedup_by(|one, other| one.name == other.name);
        models.truncate(MOST_MODELS);
        Ok(models)
    }

    pub(crate) async fn ask(&self, question: Question<'_>) -> Result<Answer, Broken> {
        let tools = question.tools();
        let chat = Chat {
            model: question.model,
            system: None,
            said: &[Said::Question(question.text)],
            tools: &tools,
            calls: Calls::Allowed,
            most_tokens: MOST_TOKENS,
        };
        let mut hear = |_: Piece<'_>| {};
        let heard = in_time(WHOLE_ANSWER, self.say(&chat, &mut hear)).await?;
        Ok(Answer {
            text: heard.text().to_owned(),
            called_the_tool: heard.calls().iter().any(|call| call.name == TOOL),
        })
    }

    /// Asks a model once, with what was said before. `hear` gets whatever comes, as it comes: all [`Piece::Text`]
    /// together is [`Heard::text`]. Dropping it ends the call. A model that takes no answer as long as `most_tokens`
    /// is asked for a shorter one.
    ///
    /// # Errors
    ///
    /// Fails if the provider does not answer to its end, whatever was heard until then.
    pub async fn chat(
        &self,
        chat: &Chat<'_>,
        hear: &mut (dyn FnMut(Piece<'_>) + Send),
    ) -> Result<Heard, Broken> {
        in_time(WHOLE_CHAT, self.say(chat, hear)).await
    }

    /// What these texts mean to a model for that, as numbers: one list for each text, in their order. All lists are of one length.
    /// `size` only asks for that length: a provider can ignore it, so whoever needs it compares. `None` leaves it to the model: many
    /// refuse to be asked. It takes no longer than `limit`.
    ///
    /// # Errors
    ///
    /// Fails if the provider does not answer so, and [`Trouble::BadAnswer`] for one that is spoken to in another way: none of
    /// those has such a model.
    pub async fn vectors(
        &self,
        model: &str,
        texts: &[String],
        size: Option<usize>,
        limit: Duration,
    ) -> Result<Vec<Vec<f32>>, Broken> {
        match &self.0 {
            Spoken::Claude(_) => Err(Trouble::BadAnswer.into()),
            Spoken::Compatible(compatible) => {
                in_time(limit, compatible.vectors(model, texts, size)).await
            }
        }
    }

    async fn say(
        &self,
        chat: &Chat<'_>,
        hear: &mut (dyn FnMut(Piece<'_>) + Send),
    ) -> Result<Heard, Broken> {
        let mut chat = *chat;
        loop {
            let said = match &self.0 {
                Spoken::Claude(claude) => claude.chat(&chat, hear).await,
                Spoken::Compatible(compatible) => compatible.chat(&chat, hear).await,
            };
            // Such a refusal comes before the first word. Each time it is less, so this comes to an end.
            let fewer = said.as_ref().err();
            match fewer.and_then(|refusal| fewer::than(chat.most_tokens, refusal)) {
                Some(fewer) => chat.most_tokens = fewer,
                None => return said,
            }
        }
    }
}

async fn in_time<T>(
    limit: Duration,
    asked: impl Future<Output = Result<T, Broken>>,
) -> Result<T, Broken> {
    let answer = timeout(limit, asked).await;
    answer.map_err(|_elapsed| Trouble::NotReached)?
}
