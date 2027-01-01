//! A thread of comments about words, and its end, while the server never learns how a `COMMIT` went.
//!
//! Such a thread is two steps. Its rows are written first, as a thread that is not there, and the room of the
//! page stores the mark, which makes it be there. The room stores again until it knows how that went, so
//! what can be lost for good is the first step. The end of a thread is one `COMMIT`, which also writes down
//! that the mark is to go.

use anyhow::{Context as _, Result, ensure};
use serde_json::Value;
use zettel_api::ApiErrorCode;
use zettel_e2e::{refused, until};
use zettel_test_support::TestDb;

use super::{Book, Change, Fate, Made, Writer, dice};

/// Whether the page of the thread has taken what the thread stands on into what it shows: that is stored some
/// time after the answer, by a transaction that names the thread.
const SHOWN: &str =
    "SELECT id::text FROM comment_threads WHERE id = $1::uuid AND quote IS NOT NULL";

/// The mark of a deleted thread that is written down as still to be taken off.
const LEFT: &str = "SELECT thread_id::text FROM comment_marks_left WHERE thread_id = $1::uuid";

impl Writer {
    /// Begins a thread about words while `lose_answer` loses the `COMMIT` of its rows, begins one that is
    /// answered, and ends that one while the `COMMIT` of its end is lost. `lose_answer` is given what the
    /// transaction says that is to lose it: what the comment says, and then the id of the thread. Returns
    /// what became of the thread that was begun, and of the end.
    ///
    /// A thread whose rows alone are stored is not there, however that `COMMIT` went. An end that is stored
    /// has left a mark in the text which nobody was given to take off: the server does that by itself, soon.
    pub(crate) async fn lose_a_thread_on_words(
        &mut self,
        db: &TestDb,
        lose_answer: impl Fn(&[u8]),
    ) -> Result<[Fate; 2]> {
        // Nothing of this is for a program.
        self.assistant = None;
        self.name_changes();
        let mut dice = dice(1);
        let begin = loop {
            if let Some(begin) = self.book.think_of(Book::COMMENT_WORDS, &mut dice) {
                break begin;
            }
            // Until a page has words.
            let write = Change::Write { below: None };
            let other = self.book.think_of(Book::TEXT, &mut dice).unwrap_or(write);
            self.book = self.book.after(other, self.send(other).await?);
        };
        lose_answer(self.book.next_title().as_bytes());
        let begun = self.unanswered(db, begin).await?;

        let made = self.send(begin).await?;
        self.book = self.book.after(begin, made);
        let Some(Made::Thread(new)) = made else {
            anyhow::bail!("{made:?} is no thread");
        };
        // What is stored of the new thread after its answer names every thread on the words of its page.
        let new = new.0.to_string();
        until("the page shows what the thread stands on", async || {
            Ok(!db.texts(SHOWN, &[&new]).await?.is_empty())
        })
        .await?;
        let end = self.book.think_of(Book::UNCOMMENT, &mut dice);
        let end = end.context("a thread about words that ends")?;
        let Change::Uncomment(at) = end else {
            anyhow::bail!("{end:?} ends no thread");
        };
        let (page, thread) = self.book.thread(at);
        let thread_id = thread.0.to_string();
        lose_answer(thread.0.as_bytes());
        let ended = self.unanswered(db, end).await?;
        if ended == Fate::Stored {
            until("the mark of the thread is off its words", async || {
                let blocks = self.member.call("get_page_blocks", &[&page]);
                let blocks: Value = blocks.get().await?;
                let is_off = !blocks.to_string().contains(&thread_id);
                Ok(is_off && db.texts(LEFT, &[&thread_id]).await?.is_empty())
            })
            .await?;
        }
        ensure!(self.compare(db).await?.is_none(), "nothing was unanswered");
        Ok([begun, ended])
    }

    /// Asks for a change whose `COMMIT` is lost, and says what became of it.
    async fn unanswered(&mut self, db: &TestDb, change: Change) -> Result<Fate> {
        let code = refused(self.send(change).await)?;
        ensure!(code == ApiErrorCode::OutcomeUnknown, "{change:?}: {code:?}");
        self.unanswered = Some((change, self.book.after(change, None)));
        let fate = self.compare(db).await?;
        fate.with_context(|| format!("{change:?} shows"))
    }
}
