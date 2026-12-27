//! The files of pages. Whoever sends or reads one may be slow, so nothing here holds a connection to the
//! database while it waits for them.

mod add;
mod download;
mod findings;
mod name;
mod range;
mod read;
mod receive;
mod serve;

use std::time::Duration;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::UserId;

use crate::AppState;
use crate::app_error::AppError;
use crate::http::connections::TOTAL;
use crate::http::fair::{FairLine, Place, Size};
use crate::http::turns::Room;

pub(crate) use findings::Findings;
pub(crate) use receive::receive;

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
    crowd: 0,
};

/// A browser asks for all pictures of a page at once, up to 128 with HTTP/2, and thirty people open one
/// together. Each that runs holds up to a megabyte if nobody reads it.
const DOWNLOADS: Size = Size {
    in_all: Room {
        running: 200,
        waiting: 380,
    },
    for_each: Room {
        running: 32,
        waiting: 96,
    },
    // As many as there are connections. Everything else then waits a moment for one as well.
    crowd: TOTAL - 380,
};

/// Each of them holds a connection. A hundred are left for everything else, but in a crowd.
const _: () = {
    let (up, down) = (UPLOADS.in_all, DOWNLOADS.in_all);
    assert!(up.running + up.waiting + down.running + down.waiting + 100 <= TOTAL);
};

/// How long somebody waits. Many proxies wait 60 seconds for an answer.
const PATIENCE: Duration = Duration::from_secs(50);

/// The right to send or to receive a file, until it is dropped.
type FileTurn = Place<UserId>;

/// What the uploads and downloads of a server share. Clones share it.
#[derive(Debug, Clone)]
pub struct Files {
    uploads: FairLine<UserId>,
    downloads: FairLine<UserId>,
}

impl Default for Files {
    fn default() -> Self {
        Self {
            uploads: FairLine::new(UPLOADS),
            downloads: FairLine::new(DOWNLOADS),
        }
    }
}

impl Files {
    async fn upload(&self, user: UserId) -> Result<FileTurn, AppError> {
        self.uploads.turn(user, PATIENCE).await
    }

    async fn download(&self, user: UserId) -> Result<FileTurn, AppError> {
        self.downloads.turn(user, PATIENCE).await
    }
}

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(read::list_files, add::upload_file))
        .routes(routes!(add::copy_files))
        .routes(routes!(read::download_file))
}
