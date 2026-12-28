//! What proves to a provider who pays.

use std::fmt;

/// Not shown by `Debug`, and taken out of what a provider says.
#[derive(Clone, PartialEq, Eq)]
pub struct ProviderKey(String);

/// So short a key could be a word of the text around it. No provider has one.
const LEAST: usize = 8;

impl ProviderKey {
    #[must_use]
    pub fn new(key: String) -> Self {
        Self(key)
    }

    pub(crate) fn expose(&self) -> &str {
        &self.0
    }

    /// Its last four characters, by which somebody tells two keys apart. `None` for a key that is so short that
    /// they would give much of it away.
    #[must_use]
    pub fn last_four(&self) -> Option<String> {
        let characters: Vec<char> = self.0.chars().collect();
        let last = characters.len().checked_sub(4)?;
        (last >= 12).then(|| characters.iter().skip(last).collect())
    }

    /// A provider may repeat what it was sent in the words of a refusal.
    pub(crate) fn keep_out_of(&self, text: &str) -> String {
        if self.0.len() < LEAST {
            return text.to_owned();
        }
        text.replace(&self.0, "(the key)")
    }
}

impl fmt::Debug for ProviderKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ProviderKey(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_shown_nowhere() {
        let key = ProviderKey::new("sk-made-up-0123456789".to_owned());
        assert_eq!(format!("{key:?}"), "ProviderKey(..)");
        assert_eq!(key.last_four().as_deref(), Some("6789"));
        let said = key.keep_out_of("no such key: sk-made-up-0123456789.");
        assert_eq!(said, "no such key: (the key).");
        for short in ["", "abc", "ollama", "0123456789"] {
            assert_eq!(ProviderKey::new(short.to_owned()).last_four(), None);
        }
    }
}
