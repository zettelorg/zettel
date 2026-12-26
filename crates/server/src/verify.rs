//! Looks at everything that is stored, and proves that each page opens and that each file is what was sent.
//!
//! It is what `zettel verify` does. It works beside a running server and on a restored backup, writes nothing,
//! and has a few pages and one piece of a file in memory at a time, however many there are.

use tokio::task::JoinSet;
use zettel_api::{PageId, WorkspaceId};
use zettel_collab::StoredBody;
use zettel_db::body::{BodyRef, Damage, FollowUp, Inspected};
use zettel_db::files::{BlobDamage, BlobState, FilePlace, KeptBlob};
use zettel_db::{Db, DbError, Totals, Walk};
use zettel_doc::blocks::read;
use zettel_doc::engine::{DocEngine as _, LoadError};

use crate::collab::{damage_of, load};
use crate::{Cpu, Lane};

/// How many rows are asked for at once.
const PART: u32 = 500;

/// How many pages are read at the same time. They are opened one after the other, because a large one takes a
/// lot of memory.
const READ_AT_ONCE: usize = 4;

/// What is found out on the way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    Pages {
        done: u64,
        of: u64,
    },
    Files {
        done: u64,
        of: u64,
    },
    DamagedPage {
        page: PageId,
        damage: Damage,
    },
    /// The archive of an import is in no place.
    DamagedFile {
        places: Vec<FilePlace>,
        damage: BlobDamage,
    },
}

/// What there was in the end. Whatever was deleted meanwhile does not count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Verified {
    pub pages: u64,
    pub damaged_pages: u64,
    /// Pages that are whole, and that a server has something left to do for.
    pub waiting_pages: u64,
    pub files: u64,
    pub file_bytes: u64,
    pub damaged_files: u64,
    pub uploads: u64,
}

impl Verified {
    #[must_use]
    pub fn is_whole(&self) -> bool {
        self.damaged_pages == 0 && self.damaged_files == 0
    }
}

/// Looks at every page and every file of all workspaces, or of one, and says through `tell` what it finds.
///
/// # Errors
///
/// Fails if the database cannot be asked. Then nothing is known about the rest.
pub async fn verify(
    db: &Db,
    workspace: Option<WorkspaceId>,
    mut tell: impl FnMut(News),
) -> Result<Verified, DbError> {
    let walk = workspace.map_or_else(Walk::through_all, Walk::through);
    let totals = db.totals(walk).await?;
    let mut found = Verified {
        uploads: totals.uploads,
        ..Verified::default()
    };
    verify_pages(db, walk, totals, &mut found, &mut tell).await?;
    verify_files(db, walk, totals, &mut found, &mut tell).await?;
    Ok(found)
}

async fn verify_pages(
    db: &Db,
    mut walk: Walk,
    totals: Totals,
    found: &mut Verified,
    tell: &mut impl FnMut(News),
) -> Result<(), DbError> {
    let cpu = Cpu::default();
    loop {
        let part = db.next_bodies(&mut walk, PART).await?;
        if part.is_empty() {
            return Ok(());
        }
        let mut part = part.into_iter();
        let mut running = JoinSet::new();
        loop {
            while running.len() < READ_AT_ONCE
                && let Some(body) = part.next()
            {
                running.spawn(open(db.clone(), cpu.clone(), body));
            }
            let Some(opened) = running.join_next().await else {
                break;
            };
            let opened = opened.map_err(|panic| DbError::Internal(panic.into()))?;
            count_page(opened?, found, tell);
        }
        tell(News::Pages {
            done: found.pages,
            of: totals.pages.max(found.pages),
        });
    }
}

/// What became of a page when it was opened.
enum Opened {
    Whole(FollowUp),
    Damaged(PageId, Damage),
    Gone,
}

/// As a server opens it, up to the blocks that people see.
async fn open(db: Db, cpu: Cpu, body: BodyRef) -> Result<Opened, DbError> {
    let (content, follow_up) = match db.inspect_body(&body).await? {
        Inspected::Whole { content, follow_up } => (content, follow_up),
        Inspected::Empty => return Ok(Opened::Whole(FollowUp::Done)),
        Inspected::Damaged(damage) => return Ok(Opened::Damaged(body.page_id(), damage)),
        Inspected::Gone => return Ok(Opened::Gone),
    };
    let damage = match cpu.run(Lane::Bulk, move || opens(&content)).await {
        Ok(Ok(())) => return Ok(Opened::Whole(follow_up)),
        Ok(Err(error)) => damage_of(&error),
        // The engine has gone wrong in a way that it does not catch itself, as it would in a server.
        Err(_panic) => Damage::Log,
    };
    Ok(if db.is_kept(&body).await? {
        Opened::Damaged(body.page_id(), damage)
    } else {
        Opened::Gone
    })
}

fn opens(content: &StoredBody) -> Result<(), LoadError> {
    let document = load(content)?;
    // What people see is made of these.
    let _blocks = read(&document.tree()?);
    Ok(())
}

fn count_page(opened: Opened, found: &mut Verified, tell: &mut impl FnMut(News)) {
    match opened {
        Opened::Gone => return,
        Opened::Whole(FollowUp::Done) => {}
        Opened::Whole(FollowUp::Waits) => found.waiting_pages += 1,
        Opened::Damaged(page, damage) => {
            found.damaged_pages += 1;
            tell(News::DamagedPage { page, damage });
        }
    }
    found.pages += 1;
}

async fn verify_files(
    db: &Db,
    mut walk: Walk,
    totals: Totals,
    found: &mut Verified,
    tell: &mut impl FnMut(News),
) -> Result<(), DbError> {
    loop {
        let part = db.next_blobs(&mut walk, PART).await?;
        if part.is_empty() {
            return Ok(());
        }
        for kept in &part {
            verify_file(db, kept, found, tell).await?;
            tell(News::Files {
                done: found.files,
                of: totals.files.max(found.files),
            });
        }
    }
}

async fn verify_file(
    db: &Db,
    kept: &KeptBlob,
    found: &mut Verified,
    tell: &mut impl FnMut(News),
) -> Result<(), DbError> {
    match db.inspect_blob(kept).await? {
        BlobState::Gone => return Ok(()),
        BlobState::Whole => {}
        BlobState::Damaged(damage) => {
            found.damaged_files += 1;
            let places = db.places_of(&kept.blob).await?;
            tell(News::DamagedFile { places, damage });
        }
    }
    found.files += 1;
    found.file_bytes += kept.size;
    Ok(())
}
