//! Finds pages by what a person types.
//!
//! The browser runs this as WebAssembly (`zettel-find-wasm`), so that titles appear while somebody is
//! typing, without a request. Search in the text of pages uses the same rules on the server, so that
//! both read a query the same way and never disagree about which title is better.
//!
//! | Step                                            | Entry point                     |
//! | ----------------------------------------------- | ------------------------------- |
//! | what a query may mean                           | [`understand()`]                |
//! | the same with compounds taken apart             | [`understand_in_parts`]         |
//! | the same with other spellings                   | [`respell()`]                   |
//! | which steps a search takes                      | [`Steps`]                       |
//! | what they have found                            | [`Found`]                       |
//! | how well a word of a title answers a typed one  | [`quality()`]                   |
//! | how well a title answers a query                | [`match_title`]                 |
//! | the order of the results                        | [`score()`]                     |
//! | all of it for titles, in the browser            | [`TitleIndex`]                  |
//!
//! The words that queries are compared with come from a [`Vocabulary`], which must know nothing but
//! pages that the person who searches may read. Every number that ranking depends on is in
//! [`constants`].

mod as_title;
mod best;
mod body;
mod compounds;
pub mod constants;
mod dates;
mod found;
mod index;
mod inside;
mod joined;
mod layout;
mod numbers;
mod quality;
mod respell;
mod score;
mod share;
mod spelling;
mod split;
mod stage;
mod steps;
mod tally;
mod terms;
mod title;
mod umlauts;
mod understand;
mod vocabulary;
mod wording;

#[cfg(test)]
mod testing;

pub use body::{Seen, nearness, strength};
pub use found::{Found, FoundBy, Hit, best_name};
pub use index::{Mark, TitleHit, TitleIndex, TitleRow};
pub use quality::{Likeness, quality};
pub use respell::{Respelled, respell};
pub use score::{
    Authorship, BodyMatch, Days, Favourite, InText, Outlook, Score, Signals, Standing, Visits,
    Whole, estimate, score,
};
pub use share::Share;
pub use spelling::Speller;
pub use stage::{Certainty, Stage};
pub use steps::{Spelling, Step, Steps};
pub use tally::{Mean, Tally};
pub use terms::{Alternative, Form, Rarity, Reading, Term, Terms, Typing};
pub use title::{Title, TitleMatch, has_form, match_title};
pub use understand::{understand, understand_in_parts};
pub use vocabulary::{Errors, FirstLetter, Similar, Vocabulary};
pub use wording::Wording;
pub use zettel_text::{Need, Pattern, PhraseWord, WordEnd};
