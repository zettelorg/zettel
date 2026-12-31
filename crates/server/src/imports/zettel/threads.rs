//! What was said about a page. Whoever imports it has written it here, because no file can say that somebody else did. So
//! a comment by anybody else begins with their name.

use zettel_api::{
    Comment, CommentAuthor, CommentBody, CommentBodyError, CommentSaid, ImportWarning, Inline,
    Mark, ThreadId, ThreadStatus, UserId, WIRE_LIMITS,
};
use zettel_db::imports::{ImportedComment, ImportedThread, ResolvedBy};
use zettel_doc::blocks::SOMEBODY;
use zettel_import::{Foreign, ThreadRecord};

use super::past;
use super::rewrite::{Rewrite, Where};

impl<R> Rewrite<'_, R> {
    /// The threads of a page, each with a new id. Do it before the blocks, which have their marks.
    pub(super) fn threads(&mut self, threads: Foreign<Vec<ThreadRecord>>) -> Vec<ImportedThread> {
        let threads = threads.to_translate();
        let mut made: Vec<ImportedThread> = Vec::with_capacity(threads.len());
        for thread in threads {
            let id = Foreign::new(thread.id);
            let is_there = self.threads.contains_key(&id);
            if made.len() >= WIRE_LIMITS.page_threads || is_there {
                self.leave_out(thread.comments.len());
                continue;
            }
            if let Some(thread) = self.thread(thread) {
                self.threads.insert(id, thread.id);
                made.push(thread);
            }
        }
        made
    }

    /// Whether the file says of whoever imports it that they are this person. They may say so of themselves.
    pub(super) fn is_importer(&self, person: UserId) -> bool {
        let person = Foreign::new(person);
        let importer = self.beside.importer;
        importer.is_some_and(|importer| person.says(&importer))
    }

    pub(super) fn leave_out(&mut self, comments: usize) {
        self.tally.add(ImportWarning::CommentsLeftOut, comments);
    }

    /// `None` if nothing that was said in it can be read.
    fn thread(&mut self, thread: ThreadRecord) -> Option<ImportedThread> {
        let comments = self.comments(thread.comments);
        if comments.is_empty() {
            return None;
        }
        let resolved = match thread.status {
            ThreadStatus::Open => None,
            ThreadStatus::Resolved { by, at } => {
                let is_own = by.is_some_and(|by| self.is_importer(by.user_id));
                let by = match is_own {
                    true => ResolvedBy::Importer,
                    false => ResolvedBy::Another,
                };
                Some((by, past(at)))
            }
        };
        Some(ImportedThread {
            id: ThreadId::generate(),
            // Until the page is written.
            anchor: thread.anchor,
            resolved,
            comments,
        })
    }

    /// As many as a thread can have, once those that are too long with a name before them are several.
    fn comments(&mut self, said: Vec<Comment>) -> Vec<ImportedComment> {
        let mut made = Vec::with_capacity(said.len().min(WIRE_LIMITS.thread_comments));
        let mut said = said.into_iter();
        while let Some(comment) = said.next() {
            let (created_at, edited_at) = (comment.created_at, comment.edited_at);
            let CommentSaid::Text { text, .. } = comment.said else {
                self.leave_out(1);
                continue;
            };
            let mut line = Vec::from(text);
            self.line(&mut line, Where::BesideThePage);
            let author = self.author(comment.by);
            let bodies = bodies(author.as_deref(), line);
            if bodies.is_empty() {
                self.leave_out(1);
                continue;
            }
            if made.len() + bodies.len() > WIRE_LIMITS.thread_comments {
                // What comes after it would be an answer to nothing.
                self.leave_out(1 + said.len());
                break;
            }
            self.tally.once(match author {
                Some(_) => ImportWarning::CommentByAnother,
                None => ImportWarning::CommentAsOwn,
            });
            made.extend(bodies.into_iter().map(|body| ImportedComment {
                body,
                created_at: past(created_at),
                edited_at: edited_at.map(past),
            }));
        }
        made
    }

    /// What somebody is called who has written a comment. `None` for whoever imports it.
    fn author(&self, by: CommentAuthor) -> Option<String> {
        match by {
            CommentAuthor::Person { person, .. } if self.is_importer(person.user_id) => None,
            CommentAuthor::Person { person, .. } => Some(person.display_name.as_str().to_owned()),
            CommentAuthor::Gone => Some(SOMEBODY.to_owned()),
        }
    }
}

/// This line as one comment, or as several if it is too long for one. Each of them begins with the name of who has said it,
/// if that is somebody else.
fn bodies(author: Option<&str>, line: Vec<Inline>) -> Vec<CommentBody> {
    let name = author.map_or_else(Vec::new, |author| {
        let text = |text, marks| Inline::Text { text, marks };
        vec![
            text(format!("{author}:"), vec![Mark::Bold]),
            text(" ".to_owned(), Vec::new()),
        ]
    });
    let whole: Vec<Inline> = name.iter().chain(&line).cloned().collect();
    match CommentBody::try_from(whole) {
        Ok(body) => return vec![body],
        Err(CommentBodyError::Empty) => return Vec::new(),
        Err(_too_much) => {}
    }
    let mut bodies = Vec::new();
    let mut so_far = name.clone();
    let mut rest = line.into_iter();
    let mut next = rest.next();
    while let Some(piece) = next {
        if fits(&so_far, &piece) {
            so_far.push(piece);
            next = rest.next();
            continue;
        }
        let (first, second) = split(&so_far, piece);
        let is_stuck = first.is_none() && so_far.len() == name.len();
        so_far.extend(first);
        bodies.extend(CommentBody::try_from(std::mem::replace(
            &mut so_far,
            name.clone(),
        )));
        // Nothing is longer than a comment by itself but a text, and of that there is always a first part.
        next = if is_stuck { rest.next() } else { Some(second) };
    }
    if so_far.len() > name.len() {
        bodies.extend(CommentBody::try_from(so_far));
    }
    bodies
}

/// Whether a comment can have this piece as well.
fn fits(so_far: &[Inline], piece: &Inline) -> bool {
    let line = so_far.iter().chain([piece]).cloned().collect::<Vec<_>>();
    matches!(
        CommentBody::try_from(line),
        Ok(_) | Err(CommentBodyError::Empty)
    )
}

/// As much of a text as a comment can still have, and the rest of it.
fn split(so_far: &[Inline], piece: Inline) -> (Option<Inline>, Inline) {
    let Inline::Text { text, marks } = &piece else {
        return (None, piece);
    };
    let part = |text: &str| Inline::Text {
        text: text.to_owned(),
        marks: marks.clone(),
    };
    let ends: Vec<usize> = text.char_indices().map(|(at, _)| at).skip(1).collect();
    let count = ends.partition_point(|end| fits(so_far, &part(text.split_at(*end).0)));
    match count.checked_sub(1).and_then(|last| ends.get(last)) {
        Some(end) => {
            let (first, second) = text.split_at(*end);
            (Some(part(first)), part(second))
        }
        None => (None, piece),
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn text(text: &str) -> Inline {
        Inline::Text {
            text: text.to_owned(),
            marks: Vec::new(),
        }
    }

    fn said(body: &CommentBody) -> String {
        let of = |inline: &Inline| match inline {
            Inline::Text { text, .. } => text.clone(),
            Inline::LineBreak => "\n".to_owned(),
            Inline::Mention { .. } | Inline::PageLink { .. } => String::new(),
        };
        body.as_slice().iter().map(of).collect()
    }

    /// Nothing of what somebody wrote is lost because their name stands before it, and nothing of it is without that name:
    /// it would be what the person said who imports it.
    #[test]
    fn a_comment_that_is_too_long_with_a_name_goes_on_in_another_one() {
        let longest = "x".repeat(CommentBody::MAX_CHARS);
        let of = |author, line| -> Vec<String> { bodies(author, line).iter().map(said).collect() };
        assert_eq!(of(Some("Ana"), vec![text("yes")]), ["Ana: yes"]);
        assert_eq!(of(None, vec![text(&longest)]), [&*longest]);
        assert_eq!(
            of(Some("Ana"), vec![text(&longest)]),
            [
                format!("Ana: {}", "x".repeat(1_995)),
                "Ana: xxxxx".to_owned()
            ]
        );
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn every_part_has_the_name_and_all_of_them_the_words(
            author in prop::option::of("[A-Z][a-z]{0,99}"),
            pieces in prop::collection::vec(prop_oneof![
                5 => "[a-zé🍲]{1,60}".prop_map(|it| text(&it)),
                2 => Just(Inline::LineBreak),
                1 => "[a-zé🍲]{1500,2000}".prop_map(|it| text(&it)),
            ], 1..200),
        ) {
            let words = |line: &str| line.replace('\n', "");
            let line: String = pieces.iter().map(|piece| match piece {
                Inline::Text { text, .. } => text.as_str(),
                Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => "",
            }).collect();
            let name = author.as_ref().map(|author| format!("{author}: ")).unwrap_or_default();
            let mut all = String::new();
            for body in bodies(author.as_deref(), pieces) {
                let said = said(&body);
                let own = said.strip_prefix(&name);
                prop_assert!(own.is_some(), "{said}");
                all.push_str(&words(own.unwrap_or_default()));
            }
            prop_assert_eq!(all, line);
        }
    }
}
