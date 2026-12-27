//! Whether every page opens.

use std::collections::HashSet;

use tokio::task::JoinSet;
use zettel_api::PageId;
use zettel_collab::StoredBody;
use zettel_db::body::{BodyRef, Damage, FollowUp, Inspected};
use zettel_db::{Db, DbError, is_unreadable};
use zettel_doc::blocks::read;
use zettel_doc::engine::{DocEngine as _, LoadError};

use super::{Disk, Look, News, PART, readable};
use crate::collab::{damage_of, load};
use crate::{Cpu, Lane};

/// How many pages are read at the same time. They are opened one after the other, because a large one takes a
/// lot of memory.
const READ_AT_ONCE: usize = 4;

const PAGES: &str = "pages";

/// What became of a page when it was opened.
enum Opened {
    Whole(FollowUp),
    Damaged(PageId, Damage),
    /// Postgres cannot read what is stored of it.
    Unreadable(PageId),
    Gone,
}

impl<F: FnMut(News)> Look<'_, F> {
    pub(super) async fn at_pages(&mut self) -> Result<(), DbError> {
        let is_damaged = self.damaged.contains(PAGES);
        let mut walk = self.through(PAGES);
        let mut seen = HashSet::new();
        let cpu = Cpu::default();
        loop {
            // What cannot be read here is known since the tables were read.
            let part = match readable(self.db.next_bodies(&mut walk, PART).await)? {
                Some(None) => break,
                Some(Some(part)) => part,
                None => continue,
            };
            if is_damaged {
                seen.extend(part.iter().map(|body| body.page_id()));
            }
            self.open_all(&cpu, part).await?;
            (self.tell)(News::Pages {
                done: self.found.pages,
                of: self.totals.pages.max(self.found.pages),
            });
        }
        if is_damaged {
            self.at_lost_pages(&seen).await?;
        }
        Ok(())
    }

    async fn open_all(&mut self, cpu: &Cpu, bodies: Vec<BodyRef>) -> Result<(), DbError> {
        let mut bodies = bodies.into_iter();
        let mut running = JoinSet::new();
        loop {
            while running.len() < READ_AT_ONCE
                && let Some(body) = bodies.next()
            {
                running.spawn(open(self.db.clone(), cpu.clone(), body));
            }
            let Some(opened) = running.join_next().await else {
                return Ok(());
            };
            let opened = opened.map_err(|panic| DbError::Internal(panic.into()))?;
            self.count_page(opened?);
        }
    }

    fn count_page(&mut self, opened: Opened) {
        match opened {
            Opened::Gone => return,
            Opened::Whole(FollowUp::Done) => {}
            Opened::Whole(FollowUp::Waits) => self.found.waiting_pages += 1,
            Opened::Damaged(page, damage) => self.name_page(page, damage),
            Opened::Unreadable(page) => {
                self.found.disk = Disk::Failing;
                self.name_page(page, Damage::Log);
            }
        }
        self.found.pages += 1;
    }

    fn name_page(&mut self, page: PageId, damage: Damage) {
        self.found.damaged_pages += 1;
        (self.tell)(News::DamagedPage { page, damage });
    }

    /// Names the pages that were in blocks which cannot be read, if they had any text.
    async fn at_lost_pages(&mut self, seen: &HashSet<PageId>) -> Result<(), DbError> {
        let mut walk = self.walk.by_block();
        loop {
            let part = match readable(self.db.next_documents(&mut walk).await)? {
                Some(None) => return Ok(()),
                Some(Some(part)) => part,
                None => continue,
            };
            for body in part.iter().filter(|body| !seen.contains(&body.page_id())) {
                // One that somebody has made since can be read.
                if readable(self.db.is_kept(body).await)?.is_none() {
                    self.count_page(Opened::Unreadable(body.page_id()));
                }
            }
        }
    }
}

/// As a server opens it, up to the blocks that people see.
async fn open(db: Db, cpu: Cpu, body: BodyRef) -> Result<Opened, DbError> {
    match look_into(&db, &cpu, &body).await {
        Err(error) if is_unreadable(&error) => Ok(Opened::Unreadable(body.page_id())),
        opened => opened,
    }
}

async fn look_into(db: &Db, cpu: &Cpu, body: &BodyRef) -> Result<Opened, DbError> {
    let (content, follow_up) = match db.inspect_body(body).await? {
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
    Ok(if db.is_kept(body).await? {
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
