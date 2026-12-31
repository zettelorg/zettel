//! The marks that threads have on the words they are about, when a note goes on several pages. A thread is of one page.

use std::collections::HashMap;

use zettel_api::{Block, Inline, Mark, ThreadId};
use zettel_db::imports::ImportedThread;
use zettel_doc::blocks::{lines_mut, marked};

use super::parts::Part;

/// Gives each thread to the first page that has words with its mark, and takes the mark off everywhere else. Returns those
/// of the first page, with all that are about no words.
pub(super) fn share_threads(
    parts: &mut [Part],
    threads: Vec<ImportedThread>,
) -> Vec<ImportedThread> {
    if parts.len() < 2 || threads.is_empty() {
        return threads;
    }
    let mut places: HashMap<ThreadId, usize> = HashMap::new();
    for (at, part) in parts.iter_mut().enumerate() {
        let mut is_elsewhere = false;
        for words in marked(&part.blocks) {
            is_elsewhere |= *places.entry(words.thread).or_insert(at) != at;
        }
        if is_elsewhere {
            keep_marks(&mut part.blocks, |thread| places.get(&thread) == Some(&at));
            // It was made with them.
            part.body = None;
        }
    }
    let mut first = Vec::new();
    for thread in threads {
        let place = places.get(&thread.id).filter(|place| **place > 0);
        match place.and_then(|place| parts.get_mut(*place)) {
            Some(part) => part.extras.threads.push(thread),
            None => first.push(thread),
        }
    }
    first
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
                    | Mark::Link { .. }
                    | Mark::Color { .. } => true,
                });
            }
        }
    }
}
