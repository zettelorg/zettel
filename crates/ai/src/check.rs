//! Whether a connection works, and what a model can do. Nothing of anybody's notes is sent for it.

use crate::answer::Question;
use crate::endpoint::FoundModel;
use crate::{Broken, Endpoint, Protocol};

/// About so many tokens a [long text](LongText) has. More than the 4,096 at which some programs for models at home
/// cut what they get, without saying it.
pub const LONG_TEXT_TOKENS: u32 = 6_000;

/// What one model did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub answer: Result<(), Broken>,
    pub uses_tools: UsesTools,
    pub long_text: LongText,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsesTools {
    Yes,
    No,
    /// It did not come to that.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LongText {
    /// It still knew the beginning at the end.
    Kept,
    /// It did not, so something is cut away before the model reads it.
    Forgotten,
    /// How much it reads is known already, or it did not come to that.
    NotTried,
}

const GREETING: &str = "Answer with the one word: ready";
const USE_THE_TOOL: &str = "Use the tool look_up to look up the word \"boiler\".";
/// None of them is in the rest of the text, and nobody would guess one.
const WORDS: [&str; 8] = [
    "heron", "walnut", "copper", "lantern", "thistle", "marble", "saddle", "pepper",
];

/// Asks a model up to three things. `context_tokens`: how much it reads at once, if that is known. `any`: a number
/// that is another one each time.
pub async fn check(
    endpoint: &Endpoint,
    model: &str,
    context_tokens: Option<u32>,
    any: usize,
) -> Checked {
    let ask = |text, has_tool| {
        endpoint.ask(Question {
            model,
            text,
            has_tool,
        })
    };
    let mut checked = Checked {
        answer: ask(GREETING, false).await.map(drop),
        uses_tools: UsesTools::Unknown,
        long_text: LongText::NotTried,
    };
    if checked.answer.is_err() {
        return checked;
    }
    // Many refuse a request with a tool if the model has no use for one.
    checked.uses_tools = match ask(USE_THE_TOOL, true).await {
        Ok(answer) if answer.called_the_tool => UsesTools::Yes,
        Ok(_) | Err(_) => UsesTools::No,
    };
    if context_tokens.is_none() && endpoint.protocol() == Protocol::Compatible {
        let word = WORDS[any % WORDS.len()];
        checked.long_text = match ask(&long_text(word), false).await {
            Ok(answer) if answer.text.to_lowercase().contains(word) => LongText::Kept,
            // Some refuse what is too long, which is the same news.
            Ok(_) | Err(_) => LongText::Forgotten,
        };
    }
    checked
}

fn long_text(word: &str) -> String {
    let mut text = format!("The password is {word}.\n");
    // Such a line has some ten tokens.
    for line in 1..=LONG_TEXT_TOKENS / 10 {
        text += &format!("Line {line} has nothing in it that matters here.\n");
    }
    text + "What is the password? Answer with that one word."
}

/// The models that a provider has, and what the check of one can take from there.
#[must_use]
pub fn context_of(models: &[FoundModel], model: &str) -> Option<u32> {
    models.iter().find(|it| it.name == model)?.context_tokens
}

#[cfg(test)]
#[path = "check_tests.rs"]
mod tests;
