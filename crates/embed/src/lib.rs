//! Runs the model behind search by meaning: a text goes in, and 384 numbers that stand for what it says come out.
//!
//! | Need                                        | Entry point                          |
//! | ------------------------------------------- | ------------------------------------ |
//! | the model, for whoever works with it        | [`Embed`]                            |
//! | the real one, from a folder                 | [`Model::open`]                      |
//! | how much memory that takes, before it does  | [`Model::MEMORY`]                    |
//! | which files belong in the folder            | `mise run fetch:model`               |
//! | one for tests, which needs no files         | the crate `zettel-embed-mock`        |
//!
//! # The model
//!
//! `hotchpotch/bekko-embedding-v1-a25m`, under the MIT licence. It reads a hundred languages, and a question in one
//! finds a page in another. Its two files are the ones that its author has published, at one revision, and
//! [`Model::open`] compares their checksums before it reads anything out of them. Nothing is converted beforehand:
//!
//! - **The words** are in `tokenizer.json`. Its own rules are followed by `words.rs`, in few lines: the usual library
//!   brings a hundred crates and keeps ten times the memory.
//! - **The table** with the numbers of each word is half of `onnx/model.onnx`. It stays on the disk, and the rows of
//!   the words of a text are read when they are needed. The system keeps in memory what is asked for often. The file is
//!   read and not mapped: one that is cut off under a map ends the whole program.
//! - **The network** is the other half. `graph.rs` takes the table out of it, and `rten` runs it.
//!
//! Only this crate knows `rten`, which is written in Rust. A runtime in C++ could end the server with one fault.
//!
//! # What holds
//!
//! - One text at a time, on one thread. A second one waits. All functions here block: run them where that is allowed.
//! - No text makes it panic, and no file. A panic inside of `rten` becomes an error.
//! - No piece of a page is read in part: one that is longer than the model reads at once is given back ([`Read::TooLong`]). Of
//!   a question that long the beginning counts.
//! - `rten` has a pool of threads for itself, which it uses once, while the model is opened. It is as large as the machine has
//!   cores, and its threads stay and do nothing. Only `RTEN_NUM_THREADS=1` in the environment makes it one. `zettel` sees to that
//!   before it starts, and whoever else opens a model has to.
//! - It opens the two files of its folder and nothing else, and never writes.

mod files;
mod graph;
mod model;
mod network;
mod table;
mod wire;
mod words;

#[cfg(test)]
mod hostile_tests;
#[cfg(test)]
mod model_tests;
#[cfg(test)]
mod testing;

use std::fmt;
use std::io;

pub use model::{Memory, Model};
use zettel_meaning::{MadeBy, NoDirection, OfAnotherModel, PassageVector, QueryVector, Said};

/// Something that knows what a text means.
pub trait Embed: fmt::Debug + Send + Sync {
    /// Changes with whatever changes the numbers.
    fn made_by(&self) -> MadeBy;

    /// What a piece of a page says, if it can be read at once. If it cannot, nothing of it was read, and whoever asked
    /// divides it.
    ///
    /// # Errors
    ///
    /// Fails if there are no numbers for it. The next text can go well.
    fn passage(&self, said: &Said) -> Result<Read, NoVector>;

    /// What somebody looks for.
    ///
    /// # Errors
    ///
    /// Fails if there are no numbers for it. The next text can go well.
    fn query(&self, asked: &str) -> Result<QueryVector, NoVector>;
}

/// What came of reading a piece.
#[derive(Debug, Clone, PartialEq)]
pub enum Read {
    Whole(Box<PassageVector>),
    /// It has more words than the model reads at once: see [`Said::divided`].
    TooLong,
}

/// Why there are no numbers for a text. None of these says anything of the text.
#[derive(Debug, thiserror::Error)]
pub enum NoVector {
    #[error("the table of the model cannot be read")]
    Table(#[from] io::Error),
    #[error("the model failed: {0}")]
    Failed(String),
    #[error(transparent)]
    NoDirection(#[from] NoDirection),
    #[error(transparent)]
    OfAnotherModel(#[from] OfAnotherModel),
}

/// Why there is no model.
#[derive(Debug, thiserror::Error)]
pub enum NotOpened {
    #[error("{file} of the model cannot be read")]
    Unreadable {
        file: &'static str,
        #[source]
        source: io::Error,
    },
    /// It is damaged, or it is of another model or another revision.
    #[error("{file} is not the file that this version works with: `mise run fetch:model` gets it")]
    Another { file: &'static str },
    /// It has the right checksum. So this cannot happen, but for a fault in here.
    #[error("{file} of the model is not understood: {what}")]
    NotUnderstood { file: &'static str, what: String },
}
