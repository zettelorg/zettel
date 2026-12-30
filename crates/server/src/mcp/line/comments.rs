//! What is done to the comments of a page, and to what somebody was told of them, in words. What a comment says
//! is not among them: whoever asks shows that.

use zettel_api::ThreadState;
use zettel_db::approval::{CommentDeed, InboxDeed, Marked, NewComment, Readers, Whose};
use zettel_tools::words;

/// `Answer in a comment thread on a page. Comments are read by 5 people, 1 of them a guest, and 2 of them are
/// told of it. Page: Family / Plan`
pub(super) fn comments(what: CommentDeed, readers: Readers, page: &str) -> String {
    // Whoever has a public link reads the page, and never what is said about it.
    let by = words::readers(readers.people, readers.guests, false);
    let visitors = if readers.is_public {
        " Visitors of its public link do not see comments."
    } else {
        ""
    };
    format!(
        "{}. Comments are read by {by}{}.{visitors} Page: {page}",
        done(what),
        told(what)
    )
}

/// `Mark 3 of your notifications as read. Nobody else sees that.` It names no page and no comment: the person
/// who agrees has seen them, and nobody else is to.
pub(super) fn inbox(what: InboxDeed) -> String {
    let marked = match what {
        InboxDeed::MarkRead { count } if count.get() == 1 => {
            "Mark 1 of your notifications as read".to_owned()
        }
        InboxDeed::MarkRead { count } => format!("Mark {count} of your notifications as read"),
        InboxDeed::MarkUnread => "Mark 1 of your notifications as unread".to_owned(),
        InboxDeed::Nothing => "Mark none of your notifications: they are as asked".to_owned(),
    };
    format!("{marked}. Nobody else sees that.")
}

fn done(what: CommentDeed) -> String {
    let done = match what {
        CommentDeed::Write { new, .. } => match new {
            NewComment::Thread => "Start a comment thread on a page",
            NewComment::ThreadOnWords(marked) => return on_words(marked),
            NewComment::Answer => "Answer in a comment thread on a page",
        },
        CommentDeed::Change { .. } => "Change what your comment on a page says",
        CommentDeed::SetThread(ThreadState::Resolved) => "Resolve a comment thread on a page",
        CommentDeed::SetThread(ThreadState::Open) => {
            "Open a resolved comment thread on a page again"
        }
        CommentDeed::DeleteComment(Whose::Own) => "For good: your comment on a page",
        CommentDeed::DeleteComment(Whose::Another) => {
            "For good: a comment on a page that somebody else wrote"
        }
        CommentDeed::DeleteThread { comments: 1 } => {
            "For good: a comment thread on a page, with its 1 comment, whoever wrote it"
        }
        CommentDeed::DeleteThread { comments } => {
            return format!(
                "For good: a comment thread on a page, with its {comments} comments, whoever wrote them"
            );
        }
    };
    done.to_owned()
}

/// `Start a comment thread on a page, with a mark in its text on 3 words (17 characters)`. How many they are,
/// and never which: a line shows no text of a page.
fn on_words(marked: Marked) -> String {
    let Marked { words, characters } = marked;
    let words = match words {
        1 => "1 word".to_owned(),
        words => format!("{words} words"),
    };
    let characters = match characters {
        1 => "1 character".to_owned(),
        characters => format!("{characters} characters"),
    };
    format!("Start a comment thread on a page, with a mark in its text on {words} ({characters})")
}

/// `, and 2 of them are told of it`, for what is new, and for a change that mentions somebody new.
fn told(what: CommentDeed) -> String {
    match what {
        CommentDeed::Write { told: 0, .. } => ", and nobody is told of it".to_owned(),
        CommentDeed::Write { told: 1, .. } => ", and 1 of them is told of it".to_owned(),
        CommentDeed::Write { told, .. } => format!(", and {told} of them are told of it"),
        CommentDeed::Change { told: 1 } => ", and 1 of them is told of it now".to_owned(),
        CommentDeed::Change { told: 0 }
        | CommentDeed::SetThread(_)
        | CommentDeed::DeleteComment(_)
        | CommentDeed::DeleteThread { .. } => String::new(),
        CommentDeed::Change { told } => format!(", and {told} of them are told of it now"),
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use super::*;

    const fn marked(words: u32, characters: u32) -> Marked {
        Marked { words, characters }
    }

    const fn people(people: u32, guests: u32, is_public: bool) -> Readers {
        Readers {
            people,
            guests,
            is_public,
        }
    }

    #[test]
    fn marking_notifications_has_its_line_without_a_word_of_them() {
        let three = NonZeroU32::MIN.saturating_add(2);
        for (what, says) in [
            (
                InboxDeed::MarkRead {
                    count: NonZeroU32::MIN,
                },
                "Mark 1 of your notifications as read. Nobody else sees that.",
            ),
            (
                InboxDeed::MarkRead { count: three },
                "Mark 3 of your notifications as read. Nobody else sees that.",
            ),
            (
                InboxDeed::Nothing,
                "Mark none of your notifications: they are as asked. Nobody else sees that.",
            ),
            (
                InboxDeed::MarkUnread,
                "Mark 1 of your notifications as unread. Nobody else sees that.",
            ),
        ] {
            assert_eq!(inbox(what), says);
        }
    }

    #[test]
    fn every_change_of_comments_has_its_line() {
        let page = "Family / Plan";
        let write = |new, told| CommentDeed::Write { new, told };
        for (what, readers, says) in [
            (
                write(NewComment::Thread, 0),
                people(4, 0, false),
                "Start a comment thread on a page. Comments are read by 4 people, and nobody is told of it. Page: \
                 Family / Plan",
            ),
            (
                write(NewComment::ThreadOnWords(marked(3, 17)), 1),
                people(5, 1, false),
                "Start a comment thread on a page, with a mark in its text on 3 words (17 characters). \
                 Comments are read by 5 people, 1 of them a guest, and 1 of them is told of it. Page: Family / \
                 Plan",
            ),
            (
                write(NewComment::ThreadOnWords(marked(1, 1)), 0),
                people(1, 0, false),
                "Start a comment thread on a page, with a mark in its text on 1 word (1 character). Comments \
                 are read by 1 person, and nobody is told of it. Page: Family / Plan",
            ),
            (
                write(NewComment::Answer, 1),
                people(5, 1, false),
                "Answer in a comment thread on a page. Comments are read by 5 people, 1 of them a guest, and 1 of \
                 them is told of it. Page: Family / Plan",
            ),
            (
                write(NewComment::Answer, 3),
                people(5, 2, true),
                "Answer in a comment thread on a page. Comments are read by 5 people, 2 of them guests, and 3 of \
                 them are told of it. Visitors of its public link do not see comments. Page: Family / Plan",
            ),
            (
                CommentDeed::Change { told: 0 },
                people(1, 0, false),
                "Change what your comment on a page says. Comments are read by 1 person. Page: Family / Plan",
            ),
            (
                CommentDeed::Change { told: 1 },
                people(3, 0, false),
                "Change what your comment on a page says. Comments are read by 3 people, and 1 of them is told of \
                 it now. Page: Family / Plan",
            ),
            (
                CommentDeed::Change { told: 2 },
                people(3, 0, false),
                "Change what your comment on a page says. Comments are read by 3 people, and 2 of them are told \
                 of it now. Page: Family / Plan",
            ),
            (
                CommentDeed::SetThread(ThreadState::Resolved),
                people(2, 0, false),
                "Resolve a comment thread on a page. Comments are read by 2 people. Page: Family / Plan",
            ),
            (
                CommentDeed::SetThread(ThreadState::Open),
                people(2, 0, true),
                "Open a resolved comment thread on a page again. Comments are read by 2 people. Visitors of its \
                 public link do not see comments. Page: Family / Plan",
            ),
            (
                CommentDeed::DeleteComment(Whose::Own),
                people(2, 0, false),
                "For good: your comment on a page. Comments are read by 2 people. Page: Family / Plan",
            ),
            (
                CommentDeed::DeleteComment(Whose::Another),
                people(2, 0, false),
                "For good: a comment on a page that somebody else wrote. Comments are read by 2 people. Page: \
                 Family / Plan",
            ),
            (
                CommentDeed::DeleteThread { comments: 1 },
                people(2, 0, false),
                "For good: a comment thread on a page, with its 1 comment, whoever wrote it. Comments are read by \
                 2 people. Page: Family / Plan",
            ),
            (
                CommentDeed::DeleteThread { comments: 7 },
                people(2, 0, false),
                "For good: a comment thread on a page, with its 7 comments, whoever wrote them. Comments are read \
                 by 2 people. Page: Family / Plan",
            ),
        ] {
            assert_eq!(comments(what, readers, page), says);
        }
    }
}
