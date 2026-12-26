//! Members whose name a query can say. It then also means what they made.

use zettel_api::UserId;
use zettel_find::Term;
use zettel_text::{TitleWord, WordEnd, title_words};

/// The members of a workspace that the person who searches knows of, by name. Nobody else belongs here:
/// a search shows whether somebody of that name made a page.
#[derive(Debug, Clone, Default)]
pub struct People(Vec<(UserId, Vec<String>)>);

/// The shortest beginning of a name that counts, in letters. A shorter one would mean half the workspace.
const SHORTEST: usize = 3;

impl People {
    pub fn new<'n>(names: impl IntoIterator<Item = (UserId, &'n str)>) -> Self {
        let words = |name| title_words(name).words;
        let texts = |name| {
            words(name)
                .iter()
                .map(TitleWord::text)
                .map(str::to_owned)
                .collect()
        };
        Self(
            names
                .into_iter()
                .map(|(user, name)| (user, texts(name)))
                .collect(),
        )
    }

    /// Those whose first, last or any other name is what was typed.
    pub(crate) fn meant_by(&self, term: &Term) -> Vec<UserId> {
        let Some(typed) = &term.typed else {
            return Vec::new();
        };
        let may_go_on =
            typed.end == WordEnd::Open && typed.text.chars().nth(SHORTEST - 1).is_some();
        let is_named =
            |name: &String| *name == typed.text || (may_go_on && name.starts_with(&typed.text));
        let meant = self
            .0
            .iter()
            .filter(|(_, names)| names.iter().any(is_named));
        meant.map(|(user, _)| *user).collect()
    }
}
