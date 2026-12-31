//! Every number that ranking depends on, and no other module has one.
//!
//! They were fitted to the queries marked `tune` in `crates/search-eval`, and to no others. The rules
//! matter much more: halving or doubling one of these changes little. Change one only with what the
//! quality gate measures before and after in the commit message.

use crate::share::Share;

// ── The score of a page ───────────────────────────────────────────────────────────────────────────

/// It has all that was typed, wherever it is. Of a page that lacks something a part of this is left, and of all the rest too
/// (see [`MISSING_POWER`]): so what a page has at all counts before where it has it.
pub const PRESENT: f64 = 0.2;
/// All typed words are in the title, each as the word itself.
pub const TITLE: f64 = 4.0;
/// The title has nothing but them. Multiplied by how well they match.
pub const TITLE_COVERAGE: f64 = 0.7;
/// They stand in the order they were typed. Multiplied by how well they match.
pub const TITLE_ORDER: f64 = 0.2;
/// The part of that for words that are in order, but not side by side.
pub const ORDER_WITH_GAPS: Share = Share::new(0.5);
/// All typed words are in the titles of the pages above.
pub const ABOVE: f64 = 0.7;
/// All typed words are in the text.
pub const BODY: f64 = 2.4;
/// Strength of a word in the text for being there at all.
pub const BODY_THERE: f64 = 0.85;
/// The most that repeating it adds.
pub const BODY_REPEATED: f64 = 0.06;
/// How soon repeating it stops to matter: at this many times, half of the above is reached.
pub const BODY_SATURATION: f64 = 2.4;
/// A word in the name of a tag of the page is worth so many times as much.
pub const IN_TAG: f64 = 1.5;
/// And one in a heading.
pub const IN_HEADING: f64 = 1.1;
/// And one that only a comment has.
pub const IN_COMMENT: f64 = 0.95;
/// The most words that are one passage, unless more were typed. In a longer text all typed words have to be in one, or the
/// page is a guess.
pub const PASSAGE: u32 = 90;
/// What it is worth that a long text has a typed word, but not in the passage with most of them. In it, it is worth 1.
pub const SCATTERED: f64 = 0.1;
/// How much a long text weakens the words in it.
pub const LENGTH: f64 = 0.5;
/// The length of a text that counts as usual, in words.
pub const USUAL_WORDS: f64 = 240.0;
/// The typed words stand side by side in the text.
pub const PROXIMITY: f64 = 0.95;
/// So many of the typed words as [`VERBATIM_MOST`] stand in the text just as they were typed. Three do as
/// much as a title with all of them, because three are hardly side by side by chance.
pub const VERBATIM: f64 = 5.5;
/// Strength of a word that is the name of whoever made the page. Below a word in the text.
pub const BY_PERSON: Share = Share::new(0.2);
/// The page was edited today.
pub const RECENCY: f64 = 0.1;
/// After so many days without an edit, half of that is left.
pub const RECENCY_HALF_LIFE: f64 = 120.0;
/// The person who searches opens the page all the time.
pub const VISITS: f64 = 0.3;
/// So many visits count as "all the time".
pub const VISITS_FULL: f64 = 31.0;
/// After so many days without a visit, half of their weight is left.
pub const VISITS_HALF_LIFE: f64 = 30.0;
/// It is a favourite of the person who searches.
pub const FAVOURITE: f64 = 0.1;
/// The person who searches made it.
pub const AUTHOR: f64 = 0.12;
/// Taken away for each level between the page and the top of its space.
pub const DEPTH: f64 = 0.04;
/// Further levels cost nothing.
pub const DEPTH_MOST: u8 = 6;
/// How steeply a page falls when typed words are missing from it.
pub const MISSING_POWER: f64 = 0.45;
/// Scores that differ by less than one in so many are equal: logarithms differ in their last digits
/// between a browser and a server.
pub const SCORE_STEPS: f64 = 1e9;
/// The least rarity of a word that was understood only by spelling it otherwise.
pub const LEAST_RARITY: f64 = 0.1;
/// What a word that a page need not have adds, next to one of the same rarity that it must have. Also the
/// most that all of them add. "war" in "war diary" is a common German word, but a page that has it is the
/// better answer.
pub const OPTIONAL: f64 = 0.25;
/// The typed text is a title, and nothing but that. More than all that a page can have going for it
/// otherwise, so that a pasted title always finds its page first.
pub const WHOLE_TITLE: f64 = 14.0;
/// It has every word, or something that is taken for it, and in a long text all of them in one passage. More than
/// everything else that a page can have going for it: **a page that lacks a word never comes before one that has all of
/// them**. A page that has all of them, but far from each other, stands among those that lack some.
pub const ALL_OF_IT: f64 = 40.0;
/// How much less it is to have something that is only taken for a typed word: this part of what its kind lacks.
pub const DOUBT: f64 = 1.0;
/// Taken away if a name has a typed word only with other accents: who types "resume" means `resume` a little more than
/// `résumé`, and the other way around. More than what a longer title takes from a page, and less than what a word is worth.
pub const OTHER_ACCENTS: f64 = 0.8;
/// Each of those words is certainly the one that was typed.
pub const AS_TYPED: f64 = 1.5;

// ── What the kinds of evidence are worth, see `Evidence` ───────────────────────────────────────────

/// The most that another form of a word is worth: `restoring` for `restore`. The word itself is worth all.
pub const MOST_FORM: Share = Share::new(0.85);
/// The most that a longer word is worth while the typed one goes on.
pub const MOST_BEGUN: Share = Share::new(0.82);
/// A word that only ends otherwise: `Rechnungen` for "Rechnung", or `hostel` for "host".
pub const MOST_ALIKE: Share = Share::new(0.8);
/// A longer word that begins with one that is finished.
pub const MOST_BEGINNING: Share = Share::new(0.55);
/// Another spelling.
pub const MOST_RESPELLED: Share = Share::new(0.35);
/// A longer word that has it somewhere inside.
pub const MOST_INSIDE: Share = Share::new(0.22);
/// Words that begin with its letters, or the first letters of what was typed.
pub const MOST_INITIALS: Share = Share::new(0.14);
/// A word that only begins like it.
pub const MOST_SIMILAR: Share = Share::new(0.1);

// ── And how much of that, if something is not quite it ─────────────────────────────────────────────

/// The least part of a longer word that begins with the typed one, or has it inside. The more of it was typed, the more.
pub const START: Share = Share::new(0.85);
/// Of a longer number.
pub const NUMBER_START: Share = Share::new(0.3);
/// Joined with its neighbour, a number written with separators, or two numbers written as one.
pub const JOINED: Share = Share::new(0.95);
/// Two words written as one.
pub const SPLIT: Share = Share::new(0.85);
/// A date with a year where only day and month match, or the reverse.
pub const DATE_IN_PART: Share = Share::new(0.9);
/// Taken away for each typing error in another spelling.
pub const PER_ERROR: f64 = 0.15;
/// Taken away if another spelling has another first letter.
pub const OTHER_FIRST_LETTER: f64 = 0.1;
/// Taken away if another spelling is only the beginning of the word found.
pub const ONLY_BEGINNING: f64 = 0.1;

// ── Which other spellings are tried first ─────────────────────────────────────────────────────────

/// An error counts 1. This is what it counts if only the beginning of the word was typed.
pub const COST_BEGINNING: f64 = 0.6;
/// How much a common word is preferred, times the logarithm of its pages.
pub const COST_COMMON: f64 = 0.12;

// ── Lengths of words, in characters ────────────────────────────────────────────────────────────────

/// The shortest beginning that counts of a word that another one follows, of the last word of a wording, and
/// of somebody's name. Also the shortest text that is looked for inside words.
pub const SHORTEST_PART: usize = 3;
/// What two words that may be forms of one have in common at least, if no stem says so.
pub const SAME_LETTERS: usize = 4;
/// The most letters in which each of two forms differs from the other, at the end.
pub const OTHER_LETTERS: usize = 3;
/// The shortest word that is respelled, with one error.
pub const ONE_ERROR: usize = 4;
/// The shortest word in which two errors are looked for if one explains nothing.
pub const TWO_ERRORS_IF_NEEDED: usize = 5;
/// The shortest word with two errors from the start.
pub const TWO_ERRORS: usize = 8;
/// The shortest word that is split in two.
pub const SPLIT_WORD: usize = 6;
/// The shortest word of a text that is looked at for another one at its end.
pub const COMPOUND_WORD: usize = 8;
/// The shortest word that is looked for at the end of those.
pub const INSIDE_WORD: usize = 5;
/// The fewest letters of each half.
pub const SPLIT_LETTERS: usize = 3;
/// The fewest digits of each half of a number.
pub const SPLIT_DIGITS: usize = 2;

// ── Limits ────────────────────────────────────────────────────────────────────────────────────────

/// The most terms of a query that count. The rarest are kept.
pub const TERMS: usize = 16;
/// The most other spellings tried for one word.
pub const SPELLINGS: usize = 6;
/// The most longer words tried for one that may be at their end.
pub const COMPOUNDS: usize = 32;
/// The most candidates that a search in texts looks at in one go.
pub const CANDIDATES: usize = 200;
/// How often it may go on with the next ones.
pub const ROUNDS: usize = 5;
/// So many times it does go on, if there are more, before it stops with a full list. The index only expects an order: it
/// does not know how deep in the tree a page is, or in what order the words are in its title. With one round, 10 of 120
/// searches for a common word lost pages of the first places in a workspace of 100,000 pages, and with three none did.
pub const LEAST_ROUNDS: usize = 3;
/// The most words with one beginning whose places in a text are compared.
pub const WORDS_OF_A_BEGINNING: usize = 64;
/// The fewest typed words side by side that count as the wording of a text.
pub const VERBATIM_LEAST: usize = 3;
/// More of them do not count for more.
pub const VERBATIM_MOST: usize = 5;
/// How much they need of what the page has to have, by rarity.
pub const VERBATIM_ASKED: f64 = 0.25;
/// The most places of the rarest typed word around which the others are looked for, to see how near they all are.
pub const PLACES: usize = 256;
/// The first places of the other words, which count besides those around it.
pub const FIRST_PLACES: usize = 32;
/// The most titles that the browser scores for one key.
pub const TITLES_SCORED: usize = 1_000;
/// The most titles that the browser finds.
pub const TITLES_FOUND: usize = 50;
/// A word on this many pages or fewer is rare, whatever the size of the workspace.
pub const RARE_PAGES: u32 = 5;
/// A word on fewer than one page in so many is rare.
pub const RARE_ONE_IN: u32 = 2_000;
/// The decades in which "14 march" finds `2026-03-14`: from 1900 to 2099.
pub const DECADES: std::ops::Range<u16> = 190..210;
/// With fewer pages than this that are sure, words are taken apart and looked for inside longer ones.
pub const ENOUGH: usize = 3;
/// Pages with fewer words of text say too little to be copies of each other, but where they are only guesses.
pub const COPY_WORDS: u32 = 8;
/// With more pages than this that are sure, none is looked for that lacks a word: they come first, and nobody sees more at
/// once.
pub const FULL: usize = 20;

#[cfg(test)]
#[path = "constants_tests.rs"]
mod tests;
