//! The files of pages. Whoever sends or reads one may be slow, and so may the server that one is fetched from, so nothing
//! here holds a connection to the database while it waits for them.

mod add;
mod answer;
mod bring;
mod coming;
mod download;
mod fetch;
mod findings;
mod name;
mod patience;
mod put;
mod range;
mod read;
mod receive;
mod serve;
mod waiting;

use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::{PageId, StoredFile, UploadedFile, UserId};
use zettel_db::{NamedChange, StepName};

pub(crate) use answer::{Asked, answer};
pub(crate) use bring::{Ahead, Brought, bring_ahead, bring_onto};
pub(crate) use download::Reader;
pub(crate) use name::content_disposition;
pub(crate) use read::Shown;

use crate::AppState;
use crate::app_error::AppError;
use crate::http::connections::TOTAL;
use crate::http::fair::{FairLine, Place, Size};
use crate::http::turns::{Lanes, Room};
use crate::http::{FETCHES_AT_ONCE, Haste, Hurry, Network, Parts, Together};

use self::coming::{Coming, Wanted};
use self::patience::{PATIENT, Patience};
use self::put::Showing;
use self::waiting::{ForNewPage, Waiting};

pub(crate) use findings::Findings;
pub(crate) use receive::{Arriving, receive};

/// The UI sends three at a time. The others wait for a program that does not wait for the one before. Each that
/// runs needs about a megabyte of memory.
const UPLOADS: Size = Size {
    in_all: Room {
        running: 64,
        waiting: 56,
    },
    for_each: Room {
        running: 3,
        waiting: 7,
    },
    around: &[],
    crowd: 0,
};

/// Files that the server gets from other servers. They have places of their own: some of those servers are slow, and may be so
/// for hours, and nobody who sends a file of theirs waits for that. All that one account can ask for at once has room to
/// wait. What waits is a task, which goes on without a connection: whoever asked hears after some seconds that it is still
/// coming, and what became of it if they ask again (`coming.rs`).
const FETCHES: Size = Size {
    in_all: Room {
        running: 32,
        waiting: 2 * FETCHES_AT_ONCE as usize,
    },
    for_each: Room {
        running: 3,
        waiting: FETCHES_AT_ONCE as usize,
    },
    around: &[],
    crowd: 0,
};

/// A browser asks for all pictures of a page at once, up to 128 with HTTP/2, and thirty people open one
/// together. Each that runs holds up to a megabyte if nobody reads it.
const DOWNLOADS: Size = Size {
    in_all: Room {
        running: 200,
        waiting: 280,
    },
    for_each: Room {
        running: 32,
        waiting: 96,
    },
    around: &[],
    // As many as there are connections. Everything else then waits a moment for one as well.
    crowd: TOTAL - 280,
};

/// How many files visitors with public links download at the same time. They have places of their own: they never
/// wait for somebody who is signed in, nor the other way round.
const VISITORS_AT_ONCE: usize = 48;

/// What one of them has of those at most, whatever addresses they have: the same part as of the room for pages.
const OF_ONE_VISITOR: Parts = Parts::of(VISITORS_AT_ONCE);
const OF_WIDER_NETWORKS: [usize; 2] = OF_ONE_VISITOR.wider();

const VISITS: Size = Size {
    in_all: Room {
        running: VISITORS_AT_ONCE,
        waiting: 52,
    },
    for_each: Room {
        running: OF_ONE_VISITOR.nearest(),
        waiting: 48,
    },
    around: &OF_WIDER_NETWORKS,
    crowd: 200,
};

/// Each of them holds a connection, and so does an export and whoever waits long for a file that is fetched, also for a text. Whoever waits
/// for one a moment has a place among the requests of their account, and is no longer here than any other request. Fifty-two
/// are left for all of those, but in a crowd.
const _: () = {
    let (up, down, visits) = (UPLOADS.in_all, DOWNLOADS.in_all, VISITS.in_all);
    let members = up.running + up.waiting + down.running + down.waiting;
    let files = members + visits.running + visits.waiting;
    assert!(files + crate::exports::CONNECTIONS + PATIENT + 52 <= TOTAL);
};

/// How long somebody waits. Many proxies wait 60 seconds for an answer.
const PATIENCE: Duration = Duration::from_secs(50);

/// How long a fetch waits for its turn. It does not need whoever asked, so no proxy sets the limit: the turn of the last of
/// many comes late.
const FETCH_PATIENCE: Duration = Duration::from_secs(30 * 60);

/// The right to send a file, or to have one sent, until it is dropped.
type Upload = Place<UserId>;

/// The right to receive one.
#[derive(Debug)]
pub(crate) enum FileTurn {
    OfMember {
        _place: Place<UserId>,
    },
    OfVisitor {
        _place: Place<Network>,
        _hurry: Hurry,
    },
}

/// What the uploads and downloads of a server share. Clones share it.
#[derive(Debug, Clone)]
pub struct Files {
    uploads: FairLine<UserId>,
    fetches: FairLine<UserId>,
    /// Those that somebody has asked for by themselves.
    coming: Coming<Wanted<(PageId, Showing)>, NamedChange, UploadedFile>,
    /// Those that came with a text for a page, each of which is a step before that is written.
    for_texts: Coming<Wanted<PageId>, StepName, StoredFile>,
    /// Those that came with a page to make. Nothing is stored under a name before that is made.
    for_new_pages: Coming<Wanted<ForNewPage>, (), Waiting>,
    /// All who wait for one of these.
    patience: Patience,
    downloads: FairLine<UserId>,
    visits: FairLine<Network>,
    /// How much each visitor has taken, on all their connections.
    taken: Lanes<Network, AtomicUsize>,
}

impl Default for Files {
    fn default() -> Self {
        Self {
            uploads: FairLine::new(UPLOADS),
            fetches: FairLine::new(FETCHES),
            coming: Coming::for_line(FETCHES.in_all),
            for_texts: Coming::for_line(FETCHES.in_all),
            for_new_pages: Coming::for_line(FETCHES.in_all),
            patience: Patience::default(),
            downloads: FairLine::new(DOWNLOADS),
            visits: FairLine::new(VISITS),
            taken: Lanes::default(),
        }
    }
}

impl Files {
    async fn upload(&self, user: UserId) -> Result<Upload, AppError> {
        self.uploads.turn(user, PATIENCE).await
    }

    /// The right to have another server send a file.
    async fn fetch(&self, user: UserId) -> Result<Upload, AppError> {
        self.fetches.turn(user, FETCH_PATIENCE).await
    }

    /// How many requests wait for a file that this server is fetching. For tests, which have to know when somebody does.
    #[must_use]
    pub fn waiting_for_fetches(&self) -> usize {
        self.coming.waiting() + self.for_texts.waiting() + self.for_new_pages.waiting()
    }

    async fn download(&self, user: UserId) -> Result<FileTurn, AppError> {
        let place = self.downloads.turn(user, PATIENCE).await?;
        Ok(FileTurn::OfMember { _place: place })
    }

    /// For somebody at `network`, who asks on this connection. Once it is their turn they have to be fast enough: with
    /// all the files that they take at the same time, because a browser asks for as many as there are places for one
    /// address, and each of them has only a part of the line then.
    pub(crate) async fn visit(
        &self,
        network: Network,
        connection: &Haste,
    ) -> Result<FileTurn, AppError> {
        let place = self.visits.turn(network, PATIENCE).await?;
        let taken = Together::from(self.taken.of(network, AtomicUsize::default));
        Ok(FileTurn::OfVisitor {
            _place: place,
            _hurry: connection.hurry_with(&taken),
        })
    }
}

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(read::list_files, add::upload_file))
        .routes(routes!(add::copy_files))
        .routes(routes!(fetch::fetch_file))
        .routes(routes!(read::download_file))
}
