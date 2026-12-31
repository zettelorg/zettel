//! What was said about a page. Whoever imports it has written it here, because no file can say that somebody else did. So
//! a comment by anybody else begins with their name.

use zettel_api::{
    Comment, CommentAuthor, CommentBody, CommentSaid, ImportWarning, Inline, Mark, ThreadId,
    ThreadStatus, UserId, WIRE_LIMITS,
};
use zettel_db::imports::{ImportedComment, ImportedThread, ResolvedBy};
use zettel_import::{Foreign, ThreadRecord};

use super::past;
use super::rewrite::{Rewrite, Where};

/// Whose name begins a comment of somebody who had left already.
const SOMEBODY: &str = "Someone";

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
    fn is_importer(&self, person: UserId) -> bool {
        let person = Foreign::new(person);
        let importer = self.beside.importer;
        importer.is_some_and(|importer| person.says(&importer))
    }

    fn leave_out(&mut self, comments: usize) {
        self.tally.add(ImportWarning::CommentsLeftOut, comments);
    }

    /// `None` if nothing that was said in it can be read.
    fn thread(&mut self, thread: ThreadRecord) -> Option<ImportedThread> {
        let too_many = thread.comments.len();
        self.leave_out(too_many.saturating_sub(WIRE_LIMITS.thread_comments));
        let comments = thread
            .comments
            .into_iter()
            .take(WIRE_LIMITS.thread_comments);
        let comments: Vec<_> = comments.flat_map(|comment| self.comment(comment)).collect();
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
            anchor: thread.anchor,
            resolved,
            comments,
        })
    }

    /// Mostly one comment. With a name before it, a long one can be two.
    fn comment(&mut self, comment: Comment) -> Vec<ImportedComment> {
        let CommentSaid::Text { text, .. } = comment.said else {
            self.leave_out(1);
            return Vec::new();
        };
        let mut line = Vec::from(text);
        self.line(&mut line, Where::InAComment);
        let author = match comment.by {
            CommentAuthor::Person { person, .. } if self.is_importer(person.user_id) => None,
            CommentAuthor::Person { person, .. } => Some(person.display_name.as_str().to_owned()),
            CommentAuthor::Gone => Some(SOMEBODY.to_owned()),
        };
        if let Some(author) = author {
            self.tally.once(ImportWarning::CommentByAnother);
            let name = |text, marks| Inline::Text { text, marks };
            let name = [
                name(format!("{author}:"), vec![Mark::Bold]),
                name(" ".to_owned(), Vec::new()),
            ];
            line.splice(0..0, name);
        }
        let bodies = bodies(line).into_iter().map(|body| ImportedComment {
            body,
            created_at: past(comment.created_at),
            edited_at: comment.edited_at.map(past),
        });
        bodies.collect()
    }
}

/// This line as one comment, or as several if it is too long for one.
fn bodies(line: Vec<Inline>) -> Vec<CommentBody> {
    if let Ok(body) = CommentBody::try_from(line.clone()) {
        return vec![body];
    }
    let mut bodies = Vec::new();
    let (mut so_far, mut body) = (Vec::new(), None);
    for piece in line {
        so_far.push(piece.clone());
        if let Ok(longer) = CommentBody::try_from(so_far.clone()) {
            body = Some(longer);
            continue;
        }
        // Either it is too much with this piece, or nothing of it shows yet.
        let alone = CommentBody::try_from(vec![piece.clone()]).ok();
        if body.is_some() || alone.is_some() {
            bodies.extend(body.take());
            so_far = vec![piece];
            body = alone;
        }
    }
    bodies.extend(body);
    bodies
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Inline {
        Inline::Text {
            text: text.to_owned(),
            marks: Vec::new(),
        }
    }

    /// Nothing of what somebody wrote is lost because their name stands before it.
    #[test]
    fn a_comment_that_is_too_long_with_a_name_goes_on_in_another_one() {
        let longest = "x".repeat(CommentBody::MAX_CHARS);
        let said = |bodies: &[CommentBody]| -> Vec<String> {
            let of = |inline: &Inline| match inline {
                Inline::Text { text, .. } => text.clone(),
                Inline::LineBreak => "\n".to_owned(),
                Inline::Mention { .. } | Inline::PageLink { .. } => String::new(),
            };
            let lines = bodies.iter().map(|body| body.as_slice().iter().map(of));
            lines.map(Iterator::collect).collect()
        };
        assert_eq!(
            said(&bodies(vec![text("Ana:"), text(" yes")])),
            ["Ana: yes"]
        );
        let long = bodies(vec![text("Ana:"), Inline::LineBreak, text(&longest)]);
        assert_eq!(said(&long), ["Ana:\n", &*longest]);
        assert_eq!(said(&bodies(vec![text(" "), text(&longest)])), [longest]);
        let lines = (0..150).flat_map(|_| [text("a"), Inline::LineBreak]);
        let many = said(&bodies(lines.collect()));
        assert_eq!(many.len(), 2);
        assert_eq!(many.concat(), "a\n".repeat(150));
    }
}
