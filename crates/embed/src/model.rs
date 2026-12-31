//! The model as a whole.

use std::fs::File;
use std::io::Read as _;
use std::path::Path;

use zettel_meaning::{MadeBy, PassageVector, Piece, QueryVector};

use super::files::{NETWORK, REPOSITORY, REVISION, WORDS};
use super::graph::take_apart;
use super::network::Network;
use super::table::Table;
use super::wire::WireError;
use super::words::Words;
use super::{Embed, NoVector, NotOpened};

/// The most words of a text that are read. The model could read 8,192, but nobody needs that for a piece, and time and
/// memory grow with it.
pub(crate) const MOST_WORDS: usize = 512;

/// How the files are read. Goes up with every change after which the same text has other numbers.
const READING: &str = "1";

/// The model, ready to read.
#[derive(Debug)]
pub struct Model {
    words: Words,
    table: Table<File>,
    network: Network,
}

/// How much memory a model takes, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Memory {
    /// As long as it is open. Opening it never takes more than this and [`Self::text`] together.
    pub open: usize,
    /// For the text that is being read, however long it is. There is one at a time.
    pub text: usize,
}

impl Model {
    /// `it_takes_no_more_memory_than_it_says` measures it: 105 MB and 20 MB. The rest is for what the allocator keeps
    /// for itself. The part of the file that the system keeps because it is read often is not in here: that memory is
    /// given back when somebody needs it.
    pub const MEMORY: Memory = Memory {
        open: 120 << 20,
        text: 24 << 20,
    };

    /// Opens the model in a folder. Reads 230 MB from the disk, twice for the most part, and takes a third of a second
    /// if the system has them already.
    ///
    /// # Errors
    ///
    /// Fails if a file is missing or is not the one that this version works with.
    pub fn open(folder: &Path) -> Result<Self, NotOpened> {
        let words = {
            let mut file = WORDS.open(folder)?;
            let mut text = Vec::new();
            let read = file.read_to_end(&mut text);
            read.map_err(|source| WORDS.unreadable(source))?;
            Words::read(&text).map_err(|what| WORDS.not_understood(what))?
        };
        let file = NETWORK.open(folder)?;
        let length = file.metadata();
        let length = length.map_err(|source| NETWORK.unreadable(source))?.len();
        let parts = take_apart(&file, length).map_err(|error| match error {
            WireError::Io(source) => NETWORK.unreadable(source),
            WireError::Malformed(what) => NETWORK.not_understood(what),
        })?;
        let network = Network::load(parts.network, parts.weights);
        Ok(Self {
            words,
            network: network.map_err(|what| NETWORK.not_understood(what))?,
            table: Table::new(file, parts.table.start, parts.scales.start),
        })
    }

    /// Runs something on the thread of the network, to measure it.
    #[cfg(test)]
    pub(crate) fn on_its_thread<T: Send>(&self, work: impl FnOnce() -> T + Send) -> T {
        self.network.on_its_thread(work)
    }

    /// The words of a text, as the model gets them.
    pub(crate) fn words(&self, text: &str) -> Vec<u32> {
        self.words.ids(text, MOST_WORDS)
    }

    /// The numbers of a text, before they become a direction. This model reads a question as it reads a page.
    pub(crate) fn numbers(&self, text: &str) -> Result<Vec<f32>, NoVector> {
        let words = self.words(text);
        let rows = self.table.rows(&words)?;
        self.network.run(&words, rows).map_err(NoVector::Failed)
    }
}

impl Embed for Model {
    fn made_by(&self) -> MadeBy {
        let most = MOST_WORDS.to_string();
        let files = [NETWORK.sha256, WORDS.sha256];
        MadeBy::model(&[REPOSITORY, REVISION, files[0], files[1], &most, READING])
    }

    fn passage(&self, piece: &Piece<'_>) -> Result<PassageVector, NoVector> {
        Ok(PassageVector::of(&self.numbers(&piece.said())?)?)
    }

    fn query(&self, asked: &str) -> Result<QueryVector, NoVector> {
        // A space at the end would change the numbers, and says nothing. A piece has none.
        Ok(QueryVector::of(&self.numbers(asked.trim())?)?)
    }
}
