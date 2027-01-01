//! The memory for search by meaning.
//!
//! It is set aside before the open pages get theirs (`collab/memory`), so nobody is promised the same twice. The model takes
//! most of it, however few pages there are. The rest is for the numbers of pages that somebody searches among.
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

/// The memory that search by meaning has set aside for the numbers of pages, beside that of the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeaningRoom {
    cache: usize,
}

/// This server has too little memory for search by meaning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TooLittle {
    /// What `ZETTEL_MEMORY` has to be at least.
    needed: Memory,
}

impl MeaningRoom {
    /// What the model needs, whatever else there is.
    const MODEL: usize = Model::MEMORY.open + Model::MEMORY.text;

    fn of(memory: Memory) -> Result<Self, TooLittle> {
        let most = memory.bytes() / SHARE;
        let cache = most.saturating_sub(Self::MODEL);
        let cache = cache.min((memory.bytes() / CACHE_SHARE).max(LEAST_CACHE));
        if cache < LEAST_CACHE {
            let needed = (Self::MODEL + LEAST_CACHE) * SHARE;
            return Err(TooLittle {
                needed: Memory::from_mib(needed.div_ceil(MIB)),
            });
        }
        Ok(Self { cache })
    }

    pub(super) fn cache(&self) -> usize {
        self.cache
    }

    pub(super) fn for_tests(cache: usize) -> Self {
        Self { cache }
    }
}

/// What the settings come to, before anything takes memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeaningPlan {
    Off,
    On { room: MeaningRoom, folder: PathBuf },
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
        match (Self::find(config), is_asked_for) {
            (Ok(plan), true) => plan,
            (Ok(plan), false) => {
                let mib = plan.memory() / MIB;
                tracing::info!(
                    mib,
                    "a model on this server reads the pages for search by meaning, and nothing leaves the server. ZETTEL_MEANING=off turns it off"
                );
                plan
            }
            // Nobody has asked for a model: one that is not there is no news.
            (Err(NotPossible::NoFolder), false) => Self::Off,
            (Err(error), false) => {
                tracing::warn!(
                    "there is no search by meaning: {error}. Search finds words only. ZETTEL_MEANING=off ends this line"
                );
                Self::Off
            }
            (Err(error), true) => {
                tracing::error!("ZETTEL_MEANING is on, and {error}. Search finds words only");
                Self::Off
            }
        }
    }

    fn find(config: &Config) -> Result<Self, NotPossible> {
        let folder = config.meaning_model.clone().ok_or(NotPossible::NoFolder)?;
        look_in(&folder).map_err(|error| NotPossible::NoModel {
            place: folder.display().to_string(),
            error: format!("{:#}", anyhow::Error::from(error)),
        })?;
        let room = MeaningRoom::of(config.memory);
        let room = room.map_err(|TooLittle { needed }| NotPossible::TooLittle {
            has: config.memory.bytes() / MIB,
            needed: needed.bytes() / MIB,
        })?;
        Ok(Self::On { room, folder })
    }

    /// What it sets aside, in bytes.
    pub(crate) fn memory(&self) -> usize {
        match self {
            Self::Off => 0,
            Self::On { room, .. } => MeaningRoom::MODEL + room.cache,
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
            let room = MeaningRoom::of(Memory::from_mib(mib)).unwrap();
            assert_eq!(room.cache() / MIB, cache, "{mib}");
            assert!(room.cache() + MeaningRoom::MODEL <= mib * MIB / 4);
        }
        for mib in [256, 639] {
            let TooLittle { needed } = MeaningRoom::of(Memory::from_mib(mib)).unwrap_err();
            assert_eq!(needed, Memory::from_mib(640));
        }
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
        let room = MeaningRoom::for_tests(16 * MIB);
        let folder = PathBuf::new();
        assert_eq!(MeaningPlan::On { room, folder }.memory(), 160 * MIB);
    }
}
