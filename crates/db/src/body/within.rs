//! A stored text for somebody who has memory for so much of it, and for no more.

/// What there is of a text for somebody who takes only so many bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Within<T> {
    Whole(T),
    /// It has so many bytes, which is more, and was not read.
    Longer(usize),
}

impl<T> Within<T> {
    #[must_use]
    pub fn whole(self) -> Option<T> {
        match self {
            Self::Whole(text) => Some(text),
            Self::Longer(_) => None,
        }
    }
}
