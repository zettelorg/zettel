//! How long an answer may be, for a model that takes less than it is asked for.
//!
//! Every model has a most of its own that hardly a provider tells beforehand. Asked for more it refuses the request, and
//! says so in its own words. A refusal comes before the first word, so it costs nothing to ask for less.

use crate::{Broken, Trouble};

/// With less than this a model that thinks says nothing.
const LEAST: u32 = 1_000;

/// What the limit is called in a refusal.
const LIMIT: [&str; 6] = [
    "max_tokens",
    "max_completion_tokens",
    "max_output_tokens",
    "output tokens",
    "completion tokens",
    "in the completion",
];

/// That it is too large, and not that nobody knows it.
const TOO_LARGE: [&str; 13] = [
    "too large",
    "too high",
    "too big",
    "at most",
    "up to",
    "maximum",
    "exceed",
    "greater than",
    "less than",
    "between",
    "range",
    "<=",
    " > ",
];

/// How much to ask for in place of `asked`, if this is a refusal because of that number.
pub(crate) fn than(asked: u32, refusal: &Broken) -> Option<u32> {
    if !matches!(refusal.trouble, Trouble::Refused | Trouble::TooLong) {
        return None;
    }
    let said = refusal.said.as_deref()?.to_lowercase();
    let says = |words: &[&str]| words.iter().any(|words| said.contains(words));
    if !(says(&LIMIT) && says(&TOO_LARGE)) {
        return None;
    }
    let half = Some(asked / 2).filter(|half| *half >= LEAST);
    if refusal.trouble == Trouble::TooLong {
        // The numbers in it are of the question and the answer together.
        return half;
    }
    let numbers = said.replace(',', "");
    let numbers = numbers.split(|c: char| !c.is_ascii_digit());
    let numbers = numbers.filter_map(|digits| digits.parse().ok());
    let named = numbers
        .filter(|number| (LEAST..asked).contains(number))
        .max();
    named.or(half)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refusal(trouble: Trouble, said: &str) -> Broken {
        Broken {
            trouble,
            said: Some(said.to_owned()),
            wait: None,
        }
    }

    /// In the words of several providers.
    #[test]
    fn a_model_that_writes_less_is_asked_for_what_it_says() {
        for (said, expected) in [
            (
                "max_tokens is too large: 16000. This model supports at most 4096 completion tokens, whereas you provided 16000.",
                Some(4096),
            ),
            (
                "max_tokens: 16000 > 8192, which is the maximum allowed number of output tokens for this model",
                Some(8192),
            ),
            (
                "Invalid max_tokens value, the valid range is [1, 8,192]",
                Some(8192),
            ),
            (
                "`max_completion_tokens` must be less than what the model has",
                Some(8000),
            ),
            // Nobody knows the name of it: that is another dialect.
            (
                "Unsupported parameter: 'max_tokens' is not supported with this model. Use 'max_completion_tokens'.",
                None,
            ),
            ("this model does not support tools", None),
        ] {
            assert_eq!(
                than(16_000, &refusal(Trouble::Refused, said)),
                expected,
                "{said}"
            );
        }
        let both = "This model's maximum context length is 8192 tokens. However, you requested 17000 tokens (1000 in the \
                    messages, 16000 in the completion).";
        assert_eq!(than(16_000, &refusal(Trouble::TooLong, both)), Some(8_000));
        assert_eq!(than(1_999, &refusal(Trouble::TooLong, both)), None);
        let long = "prompt is too long: 1200000 tokens > 1000000 maximum";
        assert_eq!(than(16_000, &refusal(Trouble::TooLong, long)), None);
        assert_eq!(than(16_000, &Trouble::Refused.into()), None);
    }
}
