//! Whether this server shows the previews of links that it has stored.
//!
//! Whoever runs the server can turn previews off. Then nothing is fetched, and what was fetched before is shown to
//! nobody: not to the people of a workspace, not to a program of theirs, not to a visitor. Nothing is removed for
//! that, so the same previews are there again when they are turned on.

/// Whether this server shows the previews of links that it has stored: what was found behind a link, and its
/// picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StoredPreviews {
    #[default]
    Shown,
    Hidden,
}

impl StoredPreviews {
    /// Whether anybody is given a stored preview or its picture. Each of the four that give one out asks here: the
    /// list of a page and the file of a page, for the people of the workspace and for a visitor. What only keeps
    /// or removes previews does not: turning them off removes none.
    pub(crate) fn are_given(self) -> bool {
        match self {
            Self::Shown => true,
            Self::Hidden => false,
        }
    }
}
