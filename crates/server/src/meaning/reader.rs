//! A model that reads pages and questions, wherever it is: the one of this server, or one that somebody else runs.

use std::sync::Arc;
use std::time::Instant as Clock;

use tokio::time::{Instant, sleep};
use zettel_api::{PageId, WorkspaceId};
use zettel_db::DbError;
use zettel_db::meaning::{PageReader, PageReaders, ReadSpaces};
use zettel_embed::{Embed, NoVector, Read};
use zettel_meaning::{MadeBy, PassageVector, QueryVector, Said, ruler};

use super::NotUnderstood;
use super::remote::{Refused, Stuck, Theirs};
use crate::{Cpu, CpuPanic, Lane};

/// Why nothing can be done at the moment.
#[derive(Debug, thiserror::Error)]
pub(super) enum Trouble {
    #[error(transparent)]
    Database(#[from] DbError),
    /// The disk with the model.
    #[error(transparent)]
    Model(NoVector),
    #[error(transparent)]
    Away(#[from] Stuck),
    /// Nothing goes there any more.
    #[error("another model was chosen")]
    NotWanted,
    /// The page is in the trash, or its space was closed to the assistant, while it was read.
    #[error("this page is not for the model any more")]
    NotForIt,
    /// The model fails at a piece of this page. It is tried again later.
    #[error("the model fails at a piece of the page")]
    Piece,
    #[error(transparent)]
    Cpu(#[from] CpuPanic),
}

impl From<Refused> for Trouble {
    fn from(refused: Refused) -> Self {
        match refused {
            Refused::Stuck(stuck) => Self::Away(stuck),
            Refused::NotWanted => Self::NotWanted,
            Refused::NotThisPage => Self::NotForIt,
            Refused::Database(error) => Self::Database(error),
        }
    }
}

impl Trouble {
    /// Whether nothing else would go any better. Otherwise it is about one page, or one workspace.
    pub(super) fn is_everywhere(&self) -> bool {
        match self {
            Self::Database(DbError::Unavailable(_))
            | Self::Model(_)
            | Self::Away(_)
            | Self::NotWanted => true,
            Self::Database(
                DbError::OutcomeUnknown(_)
                | DbError::Constraint { .. }
                | DbError::Refused(_)
                | DbError::RefusedNamed { .. }
                | DbError::Internal(_),
            )
            | Self::NotForIt
            | Self::Piece
            | Self::Cpu(_) => false,
        }
    }
}

/// What came of a text.
#[derive(Debug)]
pub(super) enum Reading {
    Whole(Box<PassageVector>),
    /// It has more words than the model reads at once.
    TooLong,
    /// There never will be numbers for it.
    LeftOut(NoVector),
    /// There were none this time, and the model is there. That can pass.
    Failed,
    /// It was not asked any more: it had failed at too many before.
    NotAsked,
}

impl From<Result<Read, NoVector>> for Reading {
    fn from(read: Result<Read, NoVector>) -> Self {
        match read {
            Ok(Read::Whole(vector)) => Self::Whole(vector),
            Ok(Read::TooLong) => Self::TooLong,
            Err(error) => Self::LeftOut(error),
        }
    }
}

#[derive(Debug, Clone)]
pub(super) enum Reader {
    Here(Here),
    Theirs(Arc<Theirs>),
}

/// The model that comes with the server.
#[derive(Debug, Clone)]
pub(super) struct Here {
    pub(super) model: Arc<dyn Embed>,
    pub(super) cpu: Cpu,
    /// On a small machine it rests as long as it works.
    pub(super) rests: bool,
}

/// What a reader is beside the ones that are stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Standing {
    /// Another one was chosen a moment ago.
    Former,
    /// No other one answers.
    Alone,
    /// The one before answers where this one has not read everything.
    BesideFormer,
}

impl Reader {
    /// `is_ai_on` is whether any model but the one of this server is asked. If not that one reads alone, whatever is stored.
    pub(super) fn standing(&self, stored: &PageReaders, is_ai_on: bool) -> Standing {
        let is_chosen = match (&stored.now, self) {
            (PageReader::BuiltIn, Self::Here(_)) => true,
            (PageReader::BuiltIn, Self::Theirs(_)) => false,
            (PageReader::Theirs(_), Self::Here(_)) => !is_ai_on,
            (PageReader::Theirs(model), Self::Theirs(theirs)) => {
                model.tried.made_by() == theirs.made_by()
            }
        };
        if !is_chosen {
            Standing::Former
        } else if is_ai_on && !stored.earlier.is_empty() {
            Standing::BesideFormer
        } else {
            Standing::Alone
        }
    }

    pub(super) fn made_by(&self) -> MadeBy {
        match self {
            Self::Here(here) => here.model.made_by(),
            Self::Theirs(theirs) => theirs.made_by(),
        }
    }

    pub(super) fn spaces(&self) -> ReadSpaces {
        match self {
            Self::Here(_) => ReadSpaces::All,
            Self::Theirs(_) => ReadSpaces::OpenToAi,
        }
    }

    /// The least cosine of a page that says something similar. It belongs to the model.
    pub(super) fn least(&self) -> f32 {
        match self {
            Self::Here(_) => ruler::BUILT_IN,
            Self::Theirs(theirs) => theirs.least(),
        }
    }

    /// How many texts it is given at once. Whoever asks something waits for so many.
    pub(super) fn at_once(&self) -> usize {
        match self {
            Self::Here(_) => 1,
            Self::Theirs(theirs) => theirs.at_once(),
        }
    }

    /// Whether it is known beforehand that this model does not read a text to its end.
    pub(super) fn is_too_long(&self, said: &Said) -> bool {
        match self {
            Self::Here(_) => false,
            Self::Theirs(theirs) => theirs.is_too_long(said),
        }
    }

    /// When it can be asked again, if it is left alone at the moment.
    pub(super) fn rests_until(&self) -> Option<Instant> {
        match self {
            Self::Here(_) => None,
            Self::Theirs(theirs) => theirs.rests_until(),
        }
    }

    /// Reads pieces of a page. What came of each is in their order.
    pub(super) async fn read(
        &self,
        of: (WorkspaceId, PageId),
        said: &[Said],
    ) -> Result<Vec<Reading>, Trouble> {
        match self {
            Self::Here(here) => here.read(said).await,
            Self::Theirs(theirs) => Ok(theirs.read(of, said).await?),
        }
    }

    /// What a question means. `place` is given back when that is computed, also if nobody waits for it any more.
    pub(super) async fn query(
        &self,
        asked: String,
        place: impl Send + 'static,
    ) -> Result<QueryVector, NotUnderstood> {
        match self {
            Self::Here(Here { model, cpu, .. }) => {
                let model = Arc::clone(model);
                let read = move || {
                    let read = model.query(&asked);
                    drop(place);
                    read
                };
                Ok(cpu.run(Lane::Meaning, read).await??)
            }
            Self::Theirs(theirs) => theirs.query(asked, place).await,
        }
    }
}

impl Here {
    /// Each in a turn of its own on the processor, so that a question of somebody goes before the next one.
    async fn read(&self, said: &[Said]) -> Result<Vec<Reading>, Trouble> {
        let mut readings = Vec::new();
        for said in said {
            let (model, said) = (Arc::clone(&self.model), said.clone());
            let compute = move || {
                let began = Clock::now();
                (model.passage(&said), began.elapsed())
            };
            let (reading, took) = self.cpu.run(Lane::Meaning, compute).await?;
            if self.rests {
                sleep(took).await;
            }
            match reading {
                Err(error @ NoVector::Table(_)) => return Err(Trouble::Model(error)),
                reading => readings.push(reading.into()),
            }
        }
        Ok(readings)
    }
}
