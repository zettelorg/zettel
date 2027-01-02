//! Why a provider did not do what it was asked for.

use std::time::Duration;

use crate::ProviderKey;

/// How much of a provider's own words is kept, in characters.
const WORDS: usize = 300;

/// What went wrong, as far as that helps whoever set the connection up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// Nothing answers there, or not in time.
    NotReached,
    /// The name leads to where no provider can be: where clouds give out credentials, or where nobody is.
    AddressNotAllowed,
    /// The address was entered as one of the network of the server, and its name leads to an address that is not
    /// of that network. See `network.rs`.
    LeadsOutside,
    KeyRefused,
    /// The account at the provider has nothing left.
    NoCredit,
    /// Too many ask at the moment.
    Busy,
    /// The provider does not know the model, or the address has a part too much or too little.
    ModelUnknown,
    /// What was sent is more than the model can read.
    TooLong,
    /// It is there and speaks another language, or too much of it.
    BadAnswer,
    /// It refuses for a reason of its own.
    Refused,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a provider did not do what it was asked for: {trouble:?}")]
pub struct Broken {
    pub trouble: Trouble,
    /// What the provider said about it, on one line and without the key. For an admin of the server only: nobody
    /// knows what it says.
    pub said: Option<String>,
    /// How long it asks to be left alone.
    pub wait: Option<Duration>,
}

impl From<Trouble> for Broken {
    fn from(trouble: Trouble) -> Self {
        Self {
            trouble,
            said: None,
            wait: None,
        }
    }
}

impl Broken {
    /// For the status of an answer.
    pub(crate) fn of_status(status: u16, said: Option<&str>, key: Option<&ProviderKey>) -> Self {
        let trouble = match status {
            401 | 403 => Trouble::KeyRefused,
            402 => Trouble::NoCredit,
            404 => Trouble::ModelUnknown,
            413 => Trouble::TooLong,
            408 | 429 | 503 | 529 => Trouble::Busy,
            // A redirect among them: it is not followed.
            100..=399 => Trouble::BadAnswer,
            400 | 422 | 500 if said.is_some_and(is_about_length) => Trouble::TooLong,
            _ => Trouble::Refused,
        };
        Self {
            trouble,
            said: said.and_then(|said| words(said, key)),
            wait: None,
        }
    }
}

/// There is no status for it, so each says it in its own words: Anthropic, `OpenAI`, vLLM, llama.cpp, and the last two are of
/// programs that read a text for its meaning.
fn is_about_length(said: &str) -> bool {
    let said = said.to_lowercase();
    let words = [
        "prompt is too long",
        "context length",
        "context_length",
        "context window",
        "context size",
        "too large to process",
        "must have less than",
    ];
    words.iter().any(|words| said.contains(words))
}

fn words(said: &str, key: Option<&ProviderKey>) -> Option<String> {
    let said = match key {
        Some(key) => key.keep_out_of(said),
        None => said.to_owned(),
    };
    let visible = said.chars().map(|c| if c.is_control() { ' ' } else { c });
    let line = visible.collect::<String>();
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = line.chars().take(WORDS).collect();
    (!short.is_empty()).then_some(short)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_says_what_to_do_about_it() {
        for (status, trouble) in [
            (307, Trouble::BadAnswer),
            (400, Trouble::Refused),
            (401, Trouble::KeyRefused),
            (402, Trouble::NoCredit),
            (403, Trouble::KeyRefused),
            (404, Trouble::ModelUnknown),
            (413, Trouble::TooLong),
            (429, Trouble::Busy),
            (500, Trouble::Refused),
            (529, Trouble::Busy),
        ] {
            assert_eq!(Broken::of_status(status, None, None), trouble.into());
        }
    }

    #[test]
    fn a_text_that_is_too_long_is_told_from_other_refusals() {
        for said in [
            "prompt is too long: 1200000 tokens > 1000000 maximum",
            "This model's maximum context length is 8192 tokens.",
            "the request exceeds the available context size, try increasing it",
            "input is too large to process. increase the physical batch size",
            "`inputs` must have less than 512 tokens. Given: 600",
        ] {
            for status in [400, 422, 500] {
                let broken = Broken::of_status(status, Some(said), None);
                assert_eq!(broken.trouble, Trouble::TooLong, "{status}: {said}");
            }
        }
        let other = Broken::of_status(400, Some("this model does not support tools"), None);
        assert_eq!(other.trouble, Trouble::Refused);
    }

    #[test]
    fn the_words_of_a_provider_are_short_and_have_no_key() {
        let key = ProviderKey::new("sk-made-up-0123456789".to_owned());
        let said = format!(
            "bad\r\n\u{1b}[31m key sk-made-up-0123456789 {}",
            "x".repeat(900)
        );
        let broken = Broken::of_status(401, Some(&said), Some(&key));
        let said = broken.said.unwrap();
        assert!(said.starts_with("bad [31m key (the key) xxx"), "{said}");
        assert_eq!(said.chars().count(), WORDS);
        assert_eq!(Broken::of_status(401, Some(" \n"), None).said, None);
    }
}
