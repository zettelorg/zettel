use std::error::Error as _;

/// The longest piece of somebody else's text that is repeated in an error.
const MAX_QUOTE: usize = 100;

/// Why somebody cannot be signed in. The texts are for the log and the admin, never for a browser.
///
/// They hold no secret, code, token or claim, whatever the provider sent: answers are described by
/// their status and by the names of missing fields, not by their content.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// The provider does not answer, or its discovery document or keys could not be read. Trying
    /// again may help, but a mistake in its settings looks the same: the text says which it is.
    #[error("the sign-in provider cannot be used right now: {0}")]
    Unavailable(String),
    /// It answered no: a used code, a wrong client secret.
    #[error("the sign-in provider refused: {0}")]
    Refused(String),
    /// Its configuration or its answer breaks a rule. Trying again does not help.
    #[error("the sign-in provider sent something unusable: {0}")]
    Invalid(String),
}

impl Error {
    pub(crate) fn unavailable(what: impl Into<String>) -> Self {
        Self::Unavailable(what.into())
    }

    pub(crate) fn invalid(what: impl Into<String>) -> Self {
        Self::Invalid(what.into())
    }

    /// The same, but a reason to try again: for work that only this kept from being done.
    pub(crate) fn for_now(self) -> Self {
        match self {
            Self::Unavailable(why) | Self::Refused(why) | Self::Invalid(why) => {
                Self::Unavailable(why)
            }
        }
    }

    /// A document that does not parse. serde's own message quotes the input, which here may be a
    /// token or an email address, so only the kind of mistake and its place are kept.
    pub(crate) fn malformed(what: &str, error: &serde_json::Error) -> Self {
        Self::Invalid(format!(
            "{what} is malformed: {:?} error at line {} column {}",
            error.classify(),
            error.line(),
            error.column()
        ))
    }
}

/// Text of the provider that may be shown: cut short, and with nothing in it that could forge a
/// line of the log. For public facts such as an address, not for anything a request sent.
pub(crate) fn quote(text: &str) -> String {
    let mut quoted: String = text.escape_debug().take(MAX_QUOTE).collect();
    if quoted.len() < text.len() {
        quoted.push('…');
    }
    quoted
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        let error = error.without_url();
        // The outer text only says that sending failed. The causes say why.
        let mut parts = vec![error.to_string()];
        let mut cause = error.source();
        while let Some(inner) = cause {
            parts.push(quote(&inner.to_string()));
            cause = inner.source();
        }
        let text = parts.join(": ");
        if error.is_builder() {
            return Self::Invalid(text);
        }
        Self::Unavailable(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_malformed_document_is_described_without_its_content() {
        let error = serde_json::from_str::<u32>(r#""ana@example.test""#).unwrap_err();
        assert!(error.to_string().contains("ana@"), "serde quotes: {error}");
        let text = Error::malformed("userinfo", &error).to_string();
        assert!(!text.contains("ana"), "{text}");
        assert!(text.contains("line 1"), "{text}");
    }

    #[test]
    fn quoted_text_is_short_and_stays_on_its_line() {
        assert_eq!(quote("https://a.test/x"), "https://a.test/x");
        assert_eq!(quote("a\nb\u{1b}[31m"), r"a\nb\u{1b}[31m");
        let long = quote(&"x".repeat(5000));
        assert_eq!(long.chars().count(), MAX_QUOTE + 1);
    }
}
