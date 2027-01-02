//! The marks that threads have on the words they are about, when a note goes on several pages. A thread is of one page.

use std::collections::HashMap;

use zettel_api::{Block, CommentQuote, Inline, Mark, ThreadAnchor, ThreadId};
use zettel_db::imports::ImportedThread;
use zettel_doc::blocks::{lines_mut, marked};

use super::parts::Part;

/// Where a thread is, by the page as it is written: on the words that have its mark there. What the file says counts only for
/// one without: that it is about the whole page, or which words it was about. This is the one place that says it.
fn anchor(words: Option<CommentQuote>, said: ThreadAnchor) -> ThreadAnchor {
    match (words, said) {
        (Some(quote), _) => ThreadAnchor::Text { quote: Some(quote) },
        (None, ThreadAnchor::Page) => ThreadAnchor::Page,
        (None, ThreadAnchor::Text { quote } | ThreadAnchor::Detached { quote }) => {
            ThreadAnchor::Detached { quote }
        }
    }
}

/// Gives each thread to the first page that has words with its mark, and takes the mark off everywhere else. The first page
/// has all that are about no words.
pub(super) fn share_threads(parts: &mut [Part], threads: Vec<ImportedThread>) {
    if threads.is_empty() {
        return;
    }
    let mut places: HashMap<ThreadId, (usize, CommentQuote)> = HashMap::new();
    for (at, part) in parts.iter_mut().enumerate() {
        let mut is_elsewhere = false;
        for words in marked(&part.blocks) {
            let (place, _) = places.entry(words.thread).or_insert((at, words.quote));
            is_elsewhere |= *place != at;
        }
        if is_elsewhere {
            let is_here = |thread| places.get(&thread).is_some_and(|(place, _)| *place == at);
            keep_marks(&mut part.blocks, is_here);
            // It was made with them.
            part.body = None;
        }
    }
    for mut thread in threads {
        let (place, words) = places.remove(&thread.id).unzip();
        thread.anchor = anchor(words, thread.anchor);
        if let Some(part) = parts.get_mut(place.unwrap_or_default()) {
            part.extras.threads.push(thread);
        }
    }
}

/// Takes the marks of all other threads off.
fn keep_marks(blocks: &mut [Block], keeps: impl Fn(ThreadId) -> bool) {
    for block in blocks {
        for inline in lines_mut(&mut block.content).into_iter().flatten() {
            if let Inline::Text { marks, .. } = inline {
                marks.retain(|mark| match mark {
                    Mark::Comment { thread_id } => keeps(*thread_id),
                    Mark::Bold
                    | Mark::Italic
                    | Mark::Underline
                    | Mark::Strike
                    | Mark::Code
                    | Mark::Math
                    | Mark::Link { .. }
                    | Mark::Color { .. } => true,
                });
            }
        }
    }
}
