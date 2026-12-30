//! Enums whose variants each have one word, the same in JSON and wherever else it is written: most
//! are stored in the database.

/// A word that names no variant.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{word:?} is not a {what}")]
pub struct UnknownWord {
    pub(crate) what: &'static str,
    pub(crate) word: String,
}

/// Gives an enum without data `ALL`, `as_str` and `TryFrom<&str>`. The `match` in `as_str` names
/// every variant, so none can be missing here. A test below holds the words
/// to the ones serde writes.
macro_rules! words {
    ($name:ident { $($variant:ident = $word:literal),+ $(,)? }) => {
        impl $name {
            /// Every variant, in the order they are declared here.
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            /// The variant's word in JSON and in the database.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $word,)+
                }
            }
        }

        impl TryFrom<&str> for $name {
            type Error = crate::words::UnknownWord;

            fn try_from(word: &str) -> Result<Self, Self::Error> {
                Self::ALL
                    .iter()
                    .copied()
                    .find(|known| known.as_str() == word)
                    .ok_or_else(|| crate::words::UnknownWord {
                        what: stringify!($name),
                        word: word.to_owned(),
                    })
            }
        }
    };
}

pub(crate) use words;

#[cfg(test)]
pub(crate) mod tests {
    use std::fmt::Debug;

    use serde::Serialize;

    use super::*;
    use crate::{
        AccountRole, AiProvider, AiTools, AiTurnFailure, AiTurnStanding, ApiErrorCode,
        AppSignInPurpose, AuditAction, BlockColor, ExportFormat, GroupEffect, ImageAlign,
        ImportItemFilter, ImportProblem, ImportSkip, ImportWarning, InstanceRole, InviteRole,
        LongLines, NewAccounts, PasswordSignIn, SpaceAssistant, SsoFailure, TextKind, ThreadState,
        TokenScope, TokenVia, VersionCause, WorkspaceRole,
    };

    fn assert_words_match_json<T>(all: &[T])
    where
        T: Copy + Debug + PartialEq + Serialize + for<'a> TryFrom<&'a str, Error = UnknownWord>,
    {
        assert!(!all.is_empty());
        for value in all {
            let json = serde_json::to_value(value).unwrap();
            assert_eq!(T::try_from(json.as_str().unwrap()).as_ref(), Ok(value));
        }
        assert!(T::try_from("").is_err());
        assert!(T::try_from("OWNER").is_err());
    }

    #[test]
    fn stored_words_are_the_ones_in_json() {
        assert_words_match_json(InstanceRole::ALL);
        assert_words_match_json(ExportFormat::ALL);
        assert_words_match_json(AiProvider::ALL);
        assert_words_match_json(AiTools::ALL);
        assert_words_match_json(AiTurnFailure::ALL);
        assert_words_match_json(AiTurnStanding::ALL);
        assert_words_match_json(SpaceAssistant::ALL);
        assert_words_match_json(WorkspaceRole::ALL);
        assert_words_match_json(InviteRole::ALL);
        assert_words_match_json(TokenScope::ALL);
        assert_words_match_json(TokenVia::ALL);
        assert_words_match_json(AuditAction::ALL);
        assert_words_match_json(ApiErrorCode::ALL);
        assert_words_match_json(TextKind::ALL);
        assert_words_match_json(BlockColor::ALL);
        assert_words_match_json(LongLines::ALL);
        assert_words_match_json(ImageAlign::ALL);
        assert_words_match_json(ImportItemFilter::ALL);
        assert_words_match_json(ImportProblem::ALL);
        assert_words_match_json(ImportSkip::ALL);
        assert_words_match_json(ImportWarning::ALL);
        assert_words_match_json(AccountRole::ALL);
        assert_words_match_json(PasswordSignIn::ALL);
        assert_words_match_json(NewAccounts::ALL);
        assert_words_match_json(GroupEffect::ALL);
        assert_words_match_json(SsoFailure::ALL);
        assert_words_match_json(AppSignInPurpose::ALL);
        assert_words_match_json(VersionCause::ALL);
        assert_words_match_json(ThreadState::ALL);
    }

    #[test]
    fn an_unknown_word_says_what_it_should_have_been() {
        let error = WorkspaceRole::try_from("king").unwrap_err();
        assert_eq!(error.to_string(), "\"king\" is not a WorkspaceRole");
    }
}
