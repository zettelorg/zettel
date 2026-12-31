//! The memory for search by meaning.
//!
//! It is set aside before the open pages get theirs (`collab/memory`), so nobody is promised the same twice. The model takes
//! most of it, however few pages there are. The rest is for the numbers of pages that somebody searches among.

use std::path::PathBuf;

use zettel_embed::Model;

use crate::{ByMeaning, Config, Memory};

const MIB: usize = 1 << 20;
/// Room for 40,000 passages. With less, a search would ask the database for most of them each time.
const LEAST_CACHE: usize = 16 * MIB;
/// No more of the memory than one part in so many is for the cache, and for all of this.
const CACHE_SHARE: usize = 16;
const SHARE: usize = 3;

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

    /// Takes the room from what there is, and gives what is left for everything else.
    fn of(memory: Memory) -> Result<(Self, Memory), TooLittle> {
        let most = memory.bytes() / SHARE;
        let cache = most.saturating_sub(Self::MODEL);
        let cache = cache.min((memory.bytes() / CACHE_SHARE).max(LEAST_CACHE));
        if cache < LEAST_CACHE {
            let needed = (Self::MODEL + LEAST_CACHE) * SHARE;
            return Err(TooLittle {
                needed: Memory::from_mib(needed.div_ceil(MIB)),
            });
        }
        Ok((Self { cache }, memory.without(Self::MODEL + cache)))
    }

    pub(super) fn cache(&self) -> usize {
        self.cache
    }

    #[cfg(test)]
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
    /// Sets the memory aside in `config`, and logs why there is none if somebody has asked for it.
    #[must_use]
    pub fn of(config: &mut Config) -> Self {
        let folder = match (config.meaning, &config.meaning_model) {
            (ByMeaning::Off, _) => return Self::Off,
            (ByMeaning::On, Some(folder)) => folder.clone(),
            (ByMeaning::On, None) => {
                tracing::error!(
                    "ZETTEL_MEANING is on, and ZETTEL_MEANING_MODEL does not say where the model is. Search finds words only"
                );
                return Self::Off;
            }
        };
        match MeaningRoom::of(config.memory) {
            Ok((room, left)) => {
                config.memory = left;
                Self::On { room, folder }
            }
            Err(TooLittle { needed }) => {
                tracing::error!(
                    has_mib = config.memory.bytes() / MIB,
                    needed_mib = needed.bytes() / MIB,
                    "ZETTEL_MEANING is on, and this server has too little memory for it. Search finds words only"
                );
                Self::Off
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rest_of_the_server_keeps_two_thirds() {
        for (mib, cache, left) in [
            (480, 16, 320),
            (512, 26, 341),
            (1024, 64, 816),
            (4096, 256, 3696),
        ] {
            let (room, rest) = MeaningRoom::of(Memory::from_mib(mib)).unwrap();
            assert_eq!(
                (room.cache() / MIB, rest.bytes() / MIB),
                (cache, left),
                "{mib}"
            );
            assert!(rest.bytes() >= Memory::from_mib(mib).bytes() / 3 * 2);
        }
        for mib in [256, 479] {
            let TooLittle { needed } = MeaningRoom::of(Memory::from_mib(mib)).unwrap_err();
            assert_eq!(needed, Memory::from_mib(480));
        }
    }

    #[test]
    fn whoever_asks_for_too_much_gets_words_and_keeps_the_memory() {
        let config = |mib, folder: Option<&str>, meaning| Config {
            memory: Memory::from_mib(mib),
            meaning,
            meaning_model: folder.map(PathBuf::from),
            ..Config::for_tests()
        };
        let on = ByMeaning::On;
        for mut config in [
            config(1024, Some("/model"), ByMeaning::Off),
            config(1024, None, on),
            config(256, Some("/model"), on),
        ] {
            let before = config.memory;
            assert_eq!(MeaningPlan::of(&mut config), MeaningPlan::Off);
            assert_eq!(config.memory, before);
        }
        let mut config = config(1024, Some("/model"), on);
        assert!(matches!(
            MeaningPlan::of(&mut config),
            MeaningPlan::On { .. }
        ));
        assert_eq!(config.memory, Memory::from_mib(816));
    }
}
