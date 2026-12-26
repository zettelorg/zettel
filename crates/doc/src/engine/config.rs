//! What the engine has to be told about the documents it holds.

use std::collections::BTreeSet;

use super::limits::Limits;

/// The names of the elements that must always have a text inside, even an empty one.
///
/// When two people start typing in an element without a text, each creates one, and the editor
/// joins the two by copying one into the other, which scrambles what they type. With an empty text
/// that came with the element, both type into the same one. So whatever [`Edit`](super::Edit) puts
/// into a document or takes out of it, the engine sees to it that these elements have one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextHolders(BTreeSet<String>);

impl TextHolders {
    #[must_use]
    pub fn contains(&self, element: &str) -> bool {
        self.0.contains(element)
    }
}

impl<const N: usize> From<[&str; N]> for TextHolders {
    fn from(names: [&str; N]) -> Self {
        Self(names.map(str::to_owned).into())
    }
}

/// The settings of one document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub limits: Limits,
    pub text_holders: TextHolders,
}

impl Config {
    /// The default limits, and these elements that must have a text.
    #[must_use]
    pub fn new(text_holders: impl Into<TextHolders>) -> Self {
        Self {
            limits: Limits::default(),
            text_holders: text_holders.into(),
        }
    }
}
