//! What the quick switcher makes of the titles that the browser finds and the pages that the server finds.
//!
//! The switcher is written in TypeScript. `web/src/features/switcher/judged.test.ts` gives it the lists in
//! `web/src/features/switcher/judged.tsv` and compares what it shows with what [`shown`] says, so what is judged here is what people
//! get.

use zettel_find::Certainty;

/// How many pages found by their title are listed while the server is asked as well.
const TITLES_SHOWN: usize = 5;

/// A page that one of the two has found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub number: u32,
    pub certainty: Certainty,
}

/// The pages in the order in which the switcher lists them, once the server has answered: the titles that are sure, which
/// were on screen before and do not move, and below them what the server has found, in its order. Titles that only
/// resemble what was typed are left to the server, but if it finds nothing at all.
#[must_use]
pub fn shown(titles: &[Hit], server: &[Hit]) -> Vec<u32> {
    let is_sure = |hit: &&Hit| hit.certainty == Certainty::Complete;
    let sure = titles.iter().filter(is_sure).take(TITLES_SHOWN);
    let guessed = titles
        .iter()
        .filter(|hit| server.is_empty() && !is_sure(hit));
    let all = sure.chain(guessed.take(TITLES_SHOWN)).chain(server);
    let mut shown = Vec::new();
    for Hit { number, .. } in all {
        if !shown.contains(number) {
            shown.push(*number);
        }
    }
    shown
}
