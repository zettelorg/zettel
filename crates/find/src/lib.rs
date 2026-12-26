//! Finds pages by what a person types.
//!
//! The browser runs this as WebAssembly (`zettel-find-wasm`), so that titles appear while somebody is
//! typing, without a request.

pub mod constants;
mod dates;
mod index;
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
mod terms;
mod title;
mod understand;
mod vocabulary;

#[cfg(test)]
mod testing;

pub use index::{FoundBy, Mark, TitleHit, TitleIndex, TitleRow};
pub use quality::quality;
pub use respell::{Respelled, respell};
pub use score::{
    Authorship, BodyMatch, Days, Favourite, Score, Signals, Standing, Visits, Whole, score,
};
pub use share::Share;
pub use spelling::Speller;
pub use stage::Stage;
pub use terms::{Alternative, Form, Rarity, Reading, Term, Terms, Typing};
pub use title::{Title, TitleMatch, is_excluded, match_title};
pub use understand::understand;
pub use vocabulary::{Errors, Similar, Vocabulary};
pub use zettel_text::{Pattern, PhraseWord, WordEnd};
