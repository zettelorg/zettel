//! The memory for search by meaning.
//!
//! It is set aside before the open pages get theirs (`collab/memory`), so nobody is promised the same twice. The model takes
//! most of it, however few pages there are. The rest is for the numbers of pages that somebody searches among.
//!
//! A model of somebody else takes no memory here. While that one reads, the open pages have it, and it goes to and fro
//! when an admin of the server chooses another model (`chosen.rs`).
//!
//! The open pages alone do without it, and keep at least half of what they would have. How large a page can be, and what
//! whoever writes the search index has, stays as it is.

use std::path::PathBuf;

use zettel_embed::Model;

use super::opening::look_in;
use crate::{ByMeaning, Config, Memory};

const MIB: usize = 1 << 20;
/// Room for 6,000 pages of three pieces, and for those that are on their way from the database. A search compares no more
/// pages than there is room for.
const LEAST_CACHE: usize = 16 * MIB;
/// No more of the memory than one part in so many is for the cache, and for all of this. Of the memory, three parts in ten
/// are for open pages, and what is taken of them is three fifths of this: see `Pools::new`.
const CACHE_SHARE: usize = 32;
const SHARE: usize = 4;

/// Where somebody else's model reads, nothing but the numbers of pages is in memory, so there is room for more of them.
const CACHE_SHARE_OF_THEIRS: usize = 16;

/// The memory for search by meaning as long as one model reads: for the numbers of pages, and for the model that comes with the
/// server if it is that one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct MeaningRoom {
    model: usize,
    cache: usize,
}

/// This server has too little memory for the model that comes with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TooLittle {
    /// What `ZETTEL_MEMORY` has to be at least.
    needed: Memory,
}

impl MeaningRoom {
    /// What the model needs, whatever else there is.
    const MODEL: usize = Model::MEMORY.open + Model::MEMORY.text;

    fn with_model(memory: Memory) -> Result<Self, TooLittle> {
        let most = memory.bytes() / SHARE;
        let cache = most.saturating_sub(Self::MODEL);
        let cache = cache.min((memory.bytes() / CACHE_SHARE).max(LEAST_CACHE));
        if cache < LEAST_CACHE {
            let needed = (Self::MODEL + LEAST_CACHE) * SHARE;
            return Err(TooLittle {
                needed: Memory::from_mib(needed.div_ceil(MIB)),
            });
        }
        Ok(Self {
            model: Self::MODEL,
            cache,
        })
    }

    fn without_model(memory: Memory) -> Self {
        let cache = (memory.bytes() / CACHE_SHARE_OF_THEIRS).max(LEAST_CACHE);
        Self {
            model: 0,
            cache: cache.min(memory.bytes() / SHARE),
        }
    }

    pub(super) fn cache(self) -> usize {
        self.cache
    }

    pub(super) fn bytes(self) -> usize {
        self.model + self.cache
    }
}

/// What there is to divide.
#[derive(Debug, Clone, Copy)]
pub(super) enum MeaningMemory {
    Of(Memory),
    /// A test has so many bytes for the numbers of pages.
    Fixed(usize),
}

impl MeaningMemory {
    pub(super) fn room(self, with_model: bool) -> MeaningRoom {
        match self {
            Self::Of(memory) if with_model => {
                let room = MeaningRoom::with_model(memory);
                room.unwrap_or_else(|_too_little| MeaningRoom::without_model(memory))
            }
            Self::Of(memory) => MeaningRoom::without_model(memory),
            Self::Fixed(cache) => MeaningRoom { model: 0, cache },
        }
    }
}

/// What the settings come to, before anything takes memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeaningPlan {
    Off,
    /// `folder` has the model that comes with the server, if that can be used here. An admin of the server can choose another
    /// one either way.
    On {
        memory: Memory,
        folder: Option<PathBuf>,
    },
}

impl MeaningPlan {
    /// Logs why there is none if somebody has asked for it. Then nothing is set aside.
    #[must_use]
    pub fn of(config: &Config) -> Self {
        let is_asked_for = match config.meaning {
            ByMeaning::Off => return Self::Off,
            ByMeaning::On => true,
            ByMeaning::WherePossible => false,
        };
        let folder = match (Self::find(config), is_asked_for) {
            (Ok(folder), true) => Some(folder),
            (Ok(folder), false) => {
                tracing::info!(
                    "there is a model on this server for search by meaning. ZETTEL_MEANING=off turns it off"
                );
                Some(folder)
            }
            // Nobody has asked for a model: one that is not there is no news.
            (Err(NotPossible::NoFolder), false) => None,
            (Err(error), false) => {
                tracing::warn!(
                    "there is no search by meaning: {error}. Search finds words only, unless an admin of the server has \
                     chosen another model. ZETTEL_MEANING=off ends this line"
                );
                None
            }
            (Err(error), true) => {
                tracing::error!(
                    "ZETTEL_MEANING is on, and {error}. Search finds words only, unless an admin of the server has chosen \
                     another model"
                );
                None
            }
        };
        let memory = config.memory;
        Self::On { memory, folder }
    }

    fn find(config: &Config) -> Result<PathBuf, NotPossible> {
        let folder = config.meaning_model.clone().ok_or(NotPossible::NoFolder)?;
        look_in(&folder).map_err(|error| NotPossible::NoModel {
            place: folder.display().to_string(),
            error: format!("{:#}", anyhow::Error::from(error)),
        })?;
        let room = MeaningRoom::with_model(config.memory);
        room.map_err(|TooLittle { needed }| NotPossible::TooLittle {
            has: config.memory.bytes() / MIB,
            needed: needed.bytes() / MIB,
        })?;
        Ok(folder)
    }

    /// What it sets aside before anybody knows which model reads, in bytes.
    pub(crate) fn memory(&self) -> usize {
        match self {
            Self::Off | Self::On { folder: None, .. } => 0,
            Self::On {
                memory,
                folder: Some(_),
            } => MeaningMemory::Of(*memory).room(true).bytes(),
        }
    }
}

/// Why there is no search by meaning.
#[derive(Debug, thiserror::Error)]
enum NotPossible {
    #[error("ZETTEL_MEANING_MODEL does not say where the model is")]
    NoFolder,
    #[error("there is no such model where ZETTEL_MEANING_MODEL says ({place}: {error})")]
    NoModel { place: String, error: String },
    #[error(
        "this server has too little memory for it: it has {has} MiB, and {needed} MiB are needed"
    )]
    TooLittle { has: usize, needed: usize },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_takes_a_quarter_of_the_memory_at_most() {
        for (mib, cache) in [(640, 16), (704, 22), (1024, 32), (4096, 128)] {
            let room = MeaningRoom::with_model(Memory::from_mib(mib)).unwrap();
            assert_eq!(room.cache() / MIB, cache, "{mib}");
            assert!(room.bytes() <= mib * MIB / 4);
        }
        for mib in [256, 639] {
            let TooLittle { needed } = MeaningRoom::with_model(Memory::from_mib(mib)).unwrap_err();
            assert_eq!(needed, Memory::from_mib(640));
        }
    }

    /// The memory of the model goes back to the open pages, and there is room for twice as many pages to search among.
    #[test]
    fn a_model_of_somebody_else_takes_none() {
        for (mib, cache) in [(64, 16), (256, 16), (512, 32), (1024, 64), (4096, 256)] {
            let room = MeaningMemory::Of(Memory::from_mib(mib)).room(false);
            assert_eq!((room.cache() / MIB, room.bytes() / MIB), (cache, cache));
        }
        let with = |mib| MeaningMemory::Of(Memory::from_mib(mib)).room(true).bytes() / MIB;
        assert_eq!((with(256), with(1024)), (16, 176));
    }

    /// Whoever has no model gets words, and keeps the memory.
    #[test]
    fn a_folder_without_the_model_costs_nothing() {
        let empty = tempfile::tempdir().unwrap();
        let config = |mib, folder: Option<&std::path::Path>, meaning| Config {
            memory: Memory::from_mib(mib),
            meaning,
            meaning_model: folder.map(PathBuf::from),
            ..Config::for_tests()
        };
        let folder = Some(empty.path());
        for config in [
            config(1024, folder, ByMeaning::Off),
            config(1024, None, ByMeaning::On),
            config(1024, folder, ByMeaning::On),
            config(1024, folder, ByMeaning::WherePossible),
            config(1024, None, ByMeaning::WherePossible),
        ] {
            assert_eq!(MeaningPlan::of(&config).memory(), 0);
        }
        let plan = MeaningPlan::On {
            memory: Memory::from_mib(640),
            folder: folder.map(PathBuf::from),
        };
        assert_eq!(plan.memory(), 160 * MIB);
    }
}
