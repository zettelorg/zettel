//! The files of pages. Whoever sends or reads one may be slow, so nothing here holds a connection to the
//! database while it waits for them.

mod add;
mod download;
mod name;
mod range;
mod read;
mod serve;

use std::time::Duration;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::UserId;

use crate::AppState;
use crate::app_error::AppError;
use crate::http::connections::TOTAL;
use crate::http::turns::{Room, Turn, Turns};

/// What is counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Lane {
    UploadsOf(UserId),
    Uploads,
    DownloadsOf(UserId),
    Downloads,
}

/// Each upload needs about a megabyte of memory. Those who wait are there for somebody who sends a few files
/// without waiting for the one before; the UI sends three at a time.
const UPLOADS_OF_ONE: Room = Room {
    running: 3,
    waiting: 7,
};
const UPLOADS: Room = Room {
    running: 64,
    waiting: 236,
};

/// How long an upload waits. Longer than most take, and shorter than proxies wait for an answer.
const UPLOAD_PATIENCE: Duration = Duration::from_secs(30);

/// A page with 60 pictures never waits, also behind a proxy that asks for all of them at once. One that nobody
/// reads holds a megabyte.
const DOWNLOADS_OF_ONE: Room = Room {
    running: 64,
    waiting: 64,
};
const DOWNLOADS: Room = Room {
    running: 300,
    waiting: 100,
};
/// Each of them holds a connection. A hundred are left for everything else.
const _: () = {
    let (up, down) = (UPLOADS, DOWNLOADS);
    assert!(up.running + up.waiting + down.running + down.waiting + 100 <= TOTAL);
};
const DOWNLOAD_PATIENCE: Duration = Duration::from_secs(20);

/// The right to send or to receive a file, until it is dropped.
type FileTurn = Turn<Lane>;

/// What the uploads and downloads of a server share. Clones share it.
#[derive(Debug, Clone, Default)]
pub struct Files {
    turns: Turns<Lane>,
}

impl Files {
    async fn upload(&self, user: UserId) -> Result<FileTurn, AppError> {
        let lanes = [
            (Lane::UploadsOf(user), UPLOADS_OF_ONE),
            (Lane::Uploads, UPLOADS),
        ];
        self.turns.turn(&lanes, UPLOAD_PATIENCE).await
    }

    async fn download(&self, user: UserId) -> Result<FileTurn, AppError> {
        let lanes = [
            (Lane::DownloadsOf(user), DOWNLOADS_OF_ONE),
            (Lane::Downloads, DOWNLOADS),
        ];
        self.turns.turn(&lanes, DOWNLOAD_PATIENCE).await
    }
}

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(read::list_files, add::upload_file))
        .routes(routes!(add::copy_files))
        .routes(routes!(read::download_file))
}
