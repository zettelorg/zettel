//! Why the text of a page was not changed, in the words of the API.

use std::sync::LazyLock;

use zettel_api::{ApiErrorCode, HeadingWords, MarkdownExtent};
use zettel_collab::{CloseReason, EditRefused, QuoteRefused};
use zettel_db::{DbError, Refusal};
use zettel_doc::blocks::{COMMENT_RANGE, WriteError};
use zettel_doc::engine::EditRefusal;
use zettel_doc::words::HeadingError;

use super::stored::PAGE_DAMAGED;
use crate::app_error::AppError;

pub(super) const BODY_CHANGED: Refusal = Refusal::new(
    ApiErrorCode::BodyChanged,
    "the page is not the version that was read any more: read it again",
);

/// For somebody who would replace a text with a version that says nothing of how much of it they know: they were given a
/// part of it, or changed something without having read the rest, or a name in it is another one by now.
pub(super) const NOT_ALL_READ: Refusal = Refusal::new(
    ApiErrorCode::BodyChanged,
    "this version does not stand for all of the text as it is now: change pieces with `exchange`, or leave `expected` \
     out: the text before is kept as a version",
);

/// For somebody who reads a page in parts.
pub(super) const CHANGED_BETWEEN_PARTS: Refusal = Refusal::new(
    ApiErrorCode::BodyChanged,
    "the page is not the version of the part that was read before any more, so this part does not go on from there: begin \
     again with part 1, or leave `expected` out if it matters little what is missing or twice between the two",
);

/// Whether somebody goes on from `before` with what stands under this heading, or with the page for `None`. Each has parts
/// of its own, by the same numbers, so whoever forgets the heading would get another text and take it for the rest.
pub(super) fn goes_on(
    before: MarkdownExtent,
    heading: Option<&HeadingWords>,
) -> Result<(), AppError> {
    let (field, message) = match (before, heading) {
        (MarkdownExtent::Section, Some(_))
        | (MarkdownExtent::Page | MarkdownExtent::PartOfPage, None) => return Ok(()),
        (MarkdownExtent::Section, None) => (
            "heading",
            "this version is of what stands under a heading, whose parts are not those of the page: send the same \
             `heading` with each `part`, or leave `expected` out to read the page",
        ),
        (MarkdownExtent::Page | MarkdownExtent::PartOfPage, Some(_)) => (
            "expected",
            "this version is of the page, and what stands under a heading has parts and a version of its own: leave \
             `expected` out for its first part, and send the version that comes with that for the next",
        ),
    };
    Err(AppError::bad_request(field, message))
}

pub(super) const TOO_LARGE: Refusal = Refusal::new(
    ApiErrorCode::PayloadTooLarge,
    "the page would get too large",
);

pub(super) const TOO_MUCH_TO_READ: Refusal = Refusal::new(
    ApiErrorCode::PayloadTooLarge,
    "this server has not enough memory to read that at once: send it in smaller parts",
);

/// For a piece that is meant wherever it is. Whoever sent it cannot send less of it.
pub(super) const TOO_MANY_PLACES_AT_ONCE: Refusal = Refusal::new(
    ApiErrorCode::PayloadTooLarge,
    "this server has not enough memory to change the text in so many places at once: leave out `all`, and say a few \
     places at a time, each with some of the text around it",
);

const TOO_MANY_BLOCKS: Refusal = Refusal::new(
    ApiErrorCode::PayloadTooLarge,
    "a page has at most 20,000 blocks: write the rest on another one",
);

const CANNOT_WRITE: Refusal = Refusal::new(
    ApiErrorCode::Unavailable,
    "the text of pages cannot be changed on this server",
);

const WORDS_GONE: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "the words to comment on are not on the page: read it again and select them once more",
);

/// The words of a limit, with the number that the limit is.
static WORDS_FULL: LazyLock<String> = LazyLock::new(|| {
    let most = COMMENT_RANGE.overlap;
    format!("some of these words have {most} comment threads, which is the most")
});

/// How somebody has said which words they want to comment on, for what is wrong with that.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WordsBy {
    /// With `start` and `end`.
    Places,
    /// With `quote`.
    Quote,
}

impl WordsBy {
    /// What is wrong with these words.
    fn wrong(self, message: impl Into<String>) -> AppError {
        let field = match self {
            Self::Places => "start",
            Self::Quote => "quote",
        };
        AppError::bad_request(field, message)
    }
}

/// For two ends of which one is no place in a document.
pub(super) fn no_place() -> AppError {
    WordsBy::Places.wrong(
        "`start` and `end` are places in the text, as an editor names the ends of a selection",
    )
}

/// Why the words that somebody has quoted are not found.
pub(super) fn not_quoted(why: QuoteRefused) -> AppError {
    match why {
        QuoteRefused::Quote(error) => WordsBy::Quote.wrong(error.to_string()),
        QuoteRefused::Page(why) => refused(why, Reached::Nothing),
    }
}

/// Why the words of a new comment thread were not marked. Then the page is as it was, and the thread is not
/// there.
pub(super) fn not_marked(why: EditRefused, words: WordsBy) -> AppError {
    let about_words = match &why {
        EditRefused::Refused(EditRefusal::RangeGone) => Some(WORDS_GONE.into()),
        EditRefused::Refused(EditRefusal::TooManyMarks { .. }) => Some(AppError::refused(
            ApiErrorCode::Conflict,
            WORDS_FULL.as_str(),
        )),
        EditRefused::Refused(EditRefusal::EmptyRange) => Some(words.wrong(match words {
            WordsBy::Places => "there is no text between `start` and `end` that takes a comment",
            WordsBy::Quote => "there is no text in the quote that takes a comment",
        })),
        EditRefused::Refused(EditRefusal::RangeTooLong { most }) => Some(words.wrong(format!(
            "a comment is about at most {} characters in {} pieces of text: take fewer words",
            most.units, most.texts,
        ))),
        // What a mark is refused for as any other edit is.
        EditRefused::Refused(
            EditRefusal::NoSuchElement
            | EditRefusal::IndexOutOfRange { .. }
            | EditRefusal::NoSuchText
            | EditRefusal::TextOutOfRange { .. }
            | EditRefusal::InsideCharacter { .. }
            | EditRefusal::NestedTooDeeply { .. }
            | EditRefusal::DocumentTooLarge { .. }
            | EditRefusal::TooManyClients { .. }
            | EditRefusal::Outdated
            | EditRefusal::EmptyName
            | EditRefusal::ForeignContent
            | EditRefusal::NumberInMark(_),
        )
        | EditRefused::TooManyBlocks { .. }
        | EditRefused::Changed
        | EditRefused::Busy
        | EditRefused::Ended(_) => None,
    };
    about_words.unwrap_or_else(|| refused(why, Reached::Nothing))
}

/// What a heading was named for: to read what stands under it, or to put a text there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HeadingFor {
    Reading,
    Writing,
}

/// For a heading that the page has not, or more than once.
pub(super) fn no_heading(why: &HeadingError, named_for: HeadingFor) -> AppError {
    let otherwise = match (why, named_for) {
        (HeadingError::Missing { .. }, _) => "",
        (HeadingError::Ambiguous { .. }, HeadingFor::Reading) => {
            "\nWhere it is the same, leave out `heading` and read the page, or the heading above the one that is meant."
        }
        (HeadingError::Ambiguous { .. }, HeadingFor::Writing) => {
            "\nWhere it is the same, exchange a piece of the section that is meant, for that piece with the new text behind it."
        }
    };
    AppError::bad_request("heading", format!("{why}{otherwise}"))
}

/// How far a change has come when the room said no.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reached {
    /// The room never looked at it.
    Nothing,
    /// The room made it, and it was on its way to the database.
    Save,
}

/// For a server that keeps no rooms.
pub(super) fn cannot_write() -> AppError {
    CANNOT_WRITE.into()
}

/// A block that can only be read. Which one it is, the message says.
pub(super) fn unwritable(error: &WriteError) -> AppError {
    AppError::bad_request("blocks", error.to_string())
}

pub(super) fn refused(why: EditRefused, reached: Reached) -> AppError {
    match (why, reached) {
        (EditRefused::Changed, _) => BODY_CHANGED.into(),
        (EditRefused::Busy, _) => AppError::PageBusy,
        (EditRefused::TooManyBlocks { .. }, _) => TOO_MANY_BLOCKS.into(),
        (EditRefused::Refused(refusal), _) => not_taken(&refusal),
        // The room is gone, and whether the last save got through, it cannot say.
        (EditRefused::Ended(_), Reached::Save) => {
            let error = anyhow::anyhow!("the room of a page has gone while it saved a change");
            DbError::OutcomeUnknown(error).into()
        }
        (EditRefused::Ended(why), Reached::Nothing) => ended(why),
    }
}

fn not_taken(refusal: &EditRefusal) -> AppError {
    match refusal {
        EditRefusal::DocumentTooLarge { .. } | EditRefusal::NestedTooDeeply { .. } => {
            TOO_LARGE.into()
        }
        // It starts over as soon as it can, or somebody was faster.
        EditRefusal::TooManyClients { .. } | EditRefusal::Outdated => AppError::PageBusy,
        EditRefusal::ForeignContent => {
            let message =
                "there is something on this page that no editor can show: replace all of it";
            AppError::refused(ApiErrorCode::Conflict, message)
        }
        EditRefusal::NoSuchElement
        | EditRefusal::IndexOutOfRange { .. }
        | EditRefusal::NoSuchText
        | EditRefusal::TextOutOfRange { .. }
        | EditRefusal::InsideCharacter { .. }
        | EditRefusal::EmptyName
        | EditRefusal::NumberInMark(_)
        | EditRefusal::RangeGone
        | EditRefusal::EmptyRange
        | EditRefusal::RangeTooLong { .. }
        | EditRefusal::TooManyMarks { .. } => AppError::Internal(anyhow::anyhow!(
            "a change of a page does not fit the page: {refusal}"
        )),
    }
}

fn ended(why: CloseReason) -> AppError {
    match why {
        CloseReason::Gone => Refusal::NO_PAGE.into(),
        CloseReason::Unreadable => PAGE_DAMAGED.into(),
        CloseReason::Stopping => {
            AppError::refused(ApiErrorCode::Unavailable, "the server is stopping")
        }
        CloseReason::TooMuchOpen => {
            let message =
                "you have so many pages open that there is no room for this one: close some";
            AppError::refused(ApiErrorCode::PageBusy, message)
        }
        CloseReason::TooLargeHere => TOO_LARGE.into(),
        // Another room opens as soon as somebody asks for it. The rest is about sockets.
        CloseReason::Restarting
        | CloseReason::Busy
        | CloseReason::StartedOver
        | CloseReason::Invalid
        | CloseReason::SignedOut
        | CloseReason::Forbidden
        | CloseReason::ClientIdTaken
        | CloseReason::TooLarge
        | CloseReason::OtherSchema => AppError::PageBusy,
    }
}

#[cfg(test)]
mod tests {
    use zettel_doc::words::QuoteError;

    use super::*;
    use crate::ApiError;

    fn code(why: EditRefused, reached: Reached) -> ApiErrorCode {
        ApiError::from(refused(why, reached)).code()
    }

    /// Whoever is told that nothing happened sends it again, and then it must not be there twice.
    #[test]
    fn a_change_that_may_be_stored_is_never_called_refused() {
        for why in CloseReason::ALL {
            let ended = || EditRefused::Ended(why);
            assert_eq!(code(ended(), Reached::Save), ApiErrorCode::OutcomeUnknown);
            assert_ne!(
                code(ended(), Reached::Nothing),
                ApiErrorCode::OutcomeUnknown
            );
        }
    }

    /// Whoever comments chooses two places, and hears what is wrong with them in words of their own.
    #[test]
    fn words_that_take_no_comment_are_refused_by_what_is_wrong_with_them() {
        let most = zettel_doc::blocks::COMMENT_RANGE;
        for (refusal, expected, is_about_them) in [
            (EditRefusal::RangeGone, ApiErrorCode::Conflict, false),
            (
                EditRefusal::TooManyMarks { most },
                ApiErrorCode::Conflict,
                false,
            ),
            (EditRefusal::EmptyRange, ApiErrorCode::BadRequest, true),
            (
                EditRefusal::RangeTooLong { most },
                ApiErrorCode::BadRequest,
                true,
            ),
        ] {
            for (words, field) in [(WordsBy::Places, "start"), (WordsBy::Quote, "quote")] {
                let error = not_marked(EditRefused::Refused(refusal.clone()), words);
                let field = is_about_them.then_some(field);
                assert_eq!(about(&error).as_deref(), field, "{refusal:?}");
                assert_eq!(ApiError::from(error).code(), expected, "{refusal:?}");
            }
        }
        let busy = ApiError::from(not_marked(EditRefused::Busy, WordsBy::Quote));
        assert_eq!(busy.code(), ApiErrorCode::PageBusy);
        assert_eq!(about(&no_place()).as_deref(), Some("start"));
    }

    #[test]
    fn a_quote_that_is_not_found_is_about_the_quote_and_a_busy_page_is_not() {
        let gone = not_quoted(QuoteError::NoText.into());
        assert_eq!(about(&gone).as_deref(), Some("quote"));
        let busy = not_quoted(EditRefused::Busy.into());
        assert_eq!(ApiError::from(busy).code(), ApiErrorCode::PageBusy);
    }

    /// The part of the request that an error is about.
    fn about(error: &AppError) -> Option<String> {
        if let AppError::BadRequest { field, .. } = error {
            Some(field.clone())
        } else {
            None
        }
    }

    #[test]
    fn every_refusal_says_what_to_do_next() {
        let too_large = EditRefusal::DocumentTooLarge { max: 1 };
        for (why, expected) in [
            (EditRefused::Busy, ApiErrorCode::PageBusy),
            (EditRefused::Changed, ApiErrorCode::BodyChanged),
            (
                EditRefused::Refused(too_large),
                ApiErrorCode::PayloadTooLarge,
            ),
            (
                EditRefused::Refused(EditRefusal::Outdated),
                ApiErrorCode::PageBusy,
            ),
            (
                EditRefused::Refused(EditRefusal::EmptyName),
                ApiErrorCode::Internal,
            ),
            (
                EditRefused::Ended(CloseReason::Gone),
                ApiErrorCode::NotFound,
            ),
            (
                EditRefused::Ended(CloseReason::Unreadable),
                ApiErrorCode::PageDamaged,
            ),
            (
                EditRefused::Ended(CloseReason::Busy),
                ApiErrorCode::PageBusy,
            ),
            (
                EditRefused::Ended(CloseReason::Stopping),
                ApiErrorCode::Unavailable,
            ),
        ] {
            assert_eq!(code(why.clone(), Reached::Nothing), expected, "{why:?}");
        }
    }
}
