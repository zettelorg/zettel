//! One connection to one provider.

use std::time::Duration;

use tokio::time::timeout;

use crate::answer::{Answer, Question};
use crate::claude::Claude;
use crate::compatible::Compatible;
use crate::{Address, Broken, ProviderKey, Trouble};

/// For one answer from beginning to end. A model on somebody's own machine may have to be loaded first.
const WHOLE_ANSWER: Duration = Duration::from_secs(180);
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
        let asked = async {
            match &self.0 {
                Spoken::Claude(claude) => claude.ask(question).await,
                Spoken::Compatible(compatible) => compatible.ask(question).await,
            }
        };
        in_time(WHOLE_ANSWER, asked).await
    }
}

async fn in_time<T>(
    limit: Duration,
    asked: impl Future<Output = Result<T, Broken>>,
) -> Result<T, Broken> {
    let answer = timeout(limit, asked).await;
    answer.map_err(|_elapsed| Trouble::NotReached)?
}
