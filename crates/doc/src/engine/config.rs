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

/// The names of the elements whose text may carry marks.
///
/// An editor deletes an element of another kind as soon as its text has a mark, with all that is in it. So a
/// mark that is put on a range of the document ([`Edit::AddMark`](super::Edit::AddMark)) goes on the texts of
/// these elements only, and leaves out whatever else lies between the two ends.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarkHolders(BTreeSet<String>);

impl MarkHolders {
    #[must_use]
    pub fn contains(&self, element: &str) -> bool {
        self.0.contains(element)
    }
}

impl<const N: usize> From<[&str; N]> for MarkHolders {
    fn from(names: [&str; N]) -> Self {
        names.into_iter().collect()
    }
}

impl<'a> FromIterator<&'a str> for MarkHolders {
    fn from_iter<I: IntoIterator<Item = &'a str>>(names: I) -> Self {
        Self(names.into_iter().map(str::to_owned).collect())
    }
}

/// The settings of one document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub limits: Limits,
    pub text_holders: TextHolders,
    pub mark_holders: MarkHolders,
}

impl Config {
    /// The default limits, and these elements that must have a text. No element takes a mark over a range
    /// until [`Config::with_marks_in`] names it.
    #[must_use]
    pub fn new(text_holders: impl Into<TextHolders>) -> Self {
        Self {
            limits: Limits::default(),
            text_holders: text_holders.into(),
            mark_holders: MarkHolders::default(),
        }
    }

    /// The same, with these elements whose text may carry marks.
    #[must_use]
    pub fn with_marks_in(mut self, mark_holders: impl Into<MarkHolders>) -> Self {
        self.mark_holders = mark_holders.into();
        self
    }
}
