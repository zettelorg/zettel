//! The model as a whole.

use std::fs::File;
use std::io::Read as _;
use std::path::Path;

use zettel_meaning::{MadeBy, PassageVector, QueryVector, Said, Size};

use super::files::{NETWORK, REPOSITORY, REVISION, WORDS};
use super::graph::take_apart;
use super::network::Network;
use super::table::Table;
use super::wire::WireError;
use super::words::Words;
use super::{Embed, NoVector, NotOpened, Read};

/// The most words of a text that are read. The model could read 8,192, but nobody needs that for a piece, and time and
/// memory grow with it.
pub(crate) const MOST_WORDS: usize = 512;

/// What runs the network. Another version can give other numbers, a little, so it is part of what the numbers are made by.
/// Its crates are pinned to it, and a test compares the lockfile.
const RUNTIME: &str = "rten 0.28.0";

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

    /// Whether a folder has the files of the model, by their names and lengths. It takes no time, so ask before memory is set
    /// aside for it. Only [`Self::open`] knows whether they are whole.
    ///
    /// # Errors
    ///
    /// Fails for the first file that is missing or another one.
    pub fn look(folder: &Path) -> Result<(), NotOpened> {
        [WORDS, NETWORK]
            .into_iter()
            .try_for_each(|file| file.look(folder))
    }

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

    /// The words of a piece, if they can be read at once.
    pub(crate) fn all_words(&self, said: &Said) -> Option<Vec<u32>> {
        // One more tells that there are more.
        let words = self.words.ids(&said.to_string(), MOST_WORDS + 1);
        (words.len() <= MOST_WORDS).then_some(words)
    }

    /// The numbers of a text, before they become a direction. This model reads a question as it reads a page.
    pub(crate) fn numbers(&self, text: &str) -> Result<Vec<f32>, NoVector> {
        self.numbers_of(&self.words(text))
    }

    fn numbers_of(&self, words: &[u32]) -> Result<Vec<f32>, NoVector> {
        let rows = self.table.rows(words)?;
        self.network.run(words, rows).map_err(NoVector::Failed)
    }
}

impl Embed for Model {
    fn made_by(&self) -> MadeBy {
        let most = MOST_WORDS.to_string();
        let files = [NETWORK.sha256, WORDS.sha256];
        MadeBy::model(
            Size::BUILT_IN,
            &[
                REPOSITORY, REVISION, files[0], files[1], &most, READING, RUNTIME,
            ],
        )
    }

    fn passage(&self, said: &Said) -> Result<Read, NoVector> {
        let Some(words) = self.all_words(said) else {
            return Ok(Read::TooLong);
        };
        let passage = PassageVector::of(self.made_by(), &self.numbers_of(&words)?)?;
        Ok(Read::Whole(Box::new(passage)))
    }

    fn query(&self, asked: &str) -> Result<QueryVector, NoVector> {
        // A space at the end would change the numbers, and says nothing. A piece has none.
        Ok(QueryVector::of(
            self.made_by(),
            &self.numbers(asked.trim())?,
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::RUNTIME;

    /// Its parts are crates of their own, and any of them can change the numbers.
    #[test]
    fn the_runtime_is_the_one_in_the_lockfile() {
        let lockfile = include_str!("../../../Cargo.lock");
        let packages = lockfile.split("[[package]]").filter_map(|package| {
            let mut lines = package.trim().lines();
            let name = lines.next()?.strip_prefix("name = \"")?.strip_suffix('"')?;
            let version = lines
                .next()?
                .strip_prefix("version = \"")?
                .strip_suffix('"')?;
            name.starts_with("rten").then_some(version)
        });
        let versions: Vec<&str> = packages.collect();
        assert_eq!(versions.len(), 9, "{versions:?}");
        let of_all = versions
            .iter()
            .all(|version| RUNTIME == format!("rten {version}"));
        assert!(
            of_all,
            "{versions:?} are not {RUNTIME}: change it, and everything is read anew"
        );
    }
}
