//! Looks at everything that is stored, and proves that each page opens, that each file is what was sent, that each
//! comment and each view of a database can be read, and that each key of a provider and each address of a public link that is kept opens.
//!
//! It is what `zettel verify` does. It works beside a running server and on a restored backup, writes nothing,
//! and has a few pages and one piece of a file in memory at a time, however many there are.
//!
//! **It goes on after what cannot be read**, so that all of the damage is known at the end. A disk that fails
//! takes blocks out of tables. So every table is read once from its first block to its last, as a backup does.
//! One that has such blocks is then not read by its keys, which would end at the first of them, but block by
//! block. Whatever other tables still know of what was in those blocks is named.

mod addresses;
mod before;
mod comments;
mod databases;
mod files;
mod keys;
mod meanings;
mod pages;
mod tables;

use std::collections::HashSet;

use zettel_api::{AiConnectionId, PageId, PublicLinkId, WorkspaceId};
use zettel_db::body::Damage;
use zettel_db::comments::DamagedComment;
use zettel_db::databases::DamagedDatabase;
use zettel_db::files::{BlobDamage, FilePlace};
use zettel_db::public::ClosedAddress;
use zettel_db::{Db, DbError, Totals, Walk, is_unreadable};

use crate::vault::SecretKeys;

pub use before::UnderAnOldKey;

/// How many rows are asked for at once.
const PART: u32 = 500;

/// What is found out on the way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    Tables {
        done: u64,
        of: u64,
    },
    Pages {
        done: u64,
        of: u64,
    },
    Files {
        done: u64,
        of: u64,
    },
    /// A part of this table cannot be read.
    DamagedTable {
        name: String,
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
    /// The key of this connection to a provider does not open with the secret key of the server.
    DamagedKey {
        connection: AiConnectionId,
    },
    /// What is kept of the address of this public link does not open with the secret key of the server, or is
    /// not the address by which the link is found. The link itself goes on working.
    DamagedAddress {
        link: PublicLinkId,
        page: PageId,
        why: ClosedAddress,
    },
    /// A thread of a page has no comment, or what is stored of it or of a comment cannot be read.
    DamagedComment(DamagedComment),
    /// What a model has made of a page is not what was stored. The server makes it anew.
    DamagedMeaning {
        page: PageId,
    },
    /// A view of a database cannot be read, or a database has none.
    DamagedDatabase(DamagedDatabase),
}

/// What became of things that are sealed with the secret key of the server: the keys of connections to
/// providers, which belong to no workspace, and addresses of public links.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sealed {
    /// None is stored.
    #[default]
    None,
    /// There is no secret key here, so nobody can say whether they open. A server without it opens none.
    NotLookedAt { stored: u64 },
    Looked {
        stored: u64,
        /// Sealed with another secret key, or not what was stored.
        damaged: u64,
    },
}

impl Sealed {
    /// What was found among `stored` sealed things, with the secret key or without.
    fn found(stored: u64, damaged: Option<u64>) -> Self {
        match damaged {
            _ if stored == 0 => Self::None,
            None => Self::NotLookedAt { stored },
            Some(damaged) => Self::Looked { stored, damaged },
        }
    }

    /// How many of them do not open.
    #[must_use]
    pub fn damaged(self) -> u64 {
        match self {
            Self::None | Self::NotLookedAt { .. } => 0,
            Self::Looked { damaged, .. } => damaged,
        }
    }
}

/// Whether Postgres could read all that it was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Disk {
    #[default]
    Sound,
    /// Some of it is not what was written there, or the disk gives an error.
    Failing,
}

/// What there was in the end. Whatever was deleted meanwhile does not count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Verified {
    pub disk: Disk,
    pub tables: u64,
    pub damaged_tables: u64,
    pub pages: u64,
    pub damaged_pages: u64,
    /// Pages that are whole, and that a server has something left to do for.
    pub waiting_pages: u64,
    pub files: u64,
    pub file_bytes: u64,
    pub damaged_files: u64,
    pub uploads: u64,
    pub comments: u64,
    /// Threads and comments.
    pub damaged_comments: u64,
    /// Notifications about a comment that is not where they say. Nothing of a comment is lost with one.
    pub damaged_notifications: u64,
    pub databases: u64,
    /// Views that cannot be read, and databases without one.
    pub damaged_databases: u64,
    /// Pages of which something is stored for search by meaning.
    pub meanings: u64,
    /// Those of which that cannot be read. It is no damage: the server makes it anew of the page.
    pub damaged_meanings: u64,
    pub keys: Sealed,
    /// The addresses of public links that a server with a secret key has kept to show them again.
    pub sealed_addresses: Sealed,
    /// How many of the damaged ones open with the secret key and are not the address of their link. The others were
    /// sealed with another key, or cannot be told from that.
    pub damaged_sealed_addresses: u64,
    /// Those that one without a secret key has kept, as they are.
    pub plain_addresses: u64,
    /// Those of them that are not the address by which their link is found.
    pub damaged_plain_addresses: u64,
    /// What the sign-in provider is asked with about people. One that does not open is no damage: the next sign-in of that
    /// person brings another one.
    pub tokens: Sealed,
    /// What a running server still has to seal again. It is no damage: it opens.
    pub under_an_old_key: UnderAnOldKey,
}

impl Verified {
    #[must_use]
    pub fn is_whole(&self) -> bool {
        let damaged = self.damaged_tables + self.damaged_pages + self.damaged_files;
        let damaged = damaged + self.damaged_comments + self.damaged_notifications;
        let damaged = damaged + self.damaged_databases + self.damaged_plain_addresses;
        self.disk == Disk::Sound
            && damaged + self.keys.damaged() + self.sealed_addresses.damaged() == 0
    }
}

/// Why nothing is known, or not of everything.
#[derive(Debug, thiserror::Error)]
pub enum VerifyError {
    /// Such a database is whole, and yet it is not what anybody has meant.
    #[error(
        "there is no account in this database, so nobody has ever used it. Is it the right one, and was the backup \
         restored into it?"
    )]
    Empty,
    #[error(transparent)]
    Database(#[from] DbError),
}

/// Looks at every table, and at every page and every file of all workspaces, or of one. Says through `tell` what
/// it finds. With the secret key of the server it also tries every key of a provider that is stored, and every
/// address of a public link.
///
/// # Errors
///
/// Fails if there is nothing to look at, or the database cannot be asked. Then nothing is known about the rest.
pub async fn verify(
    db: &Db,
    workspace: Option<WorkspaceId>,
    secret_key: Option<&SecretKeys>,
    tell: impl FnMut(News),
) -> Result<Verified, VerifyError> {
    let has_accounts = db.has_accounts().await;
    // If that cannot be read, there is something.
    if !readable(has_accounts)?.unwrap_or(true) {
        return Err(VerifyError::Empty);
    }
    let walk = workspace.map_or_else(Walk::through_all, Walk::through);
    let mut look = Look {
        db,
        walk,
        totals: Totals::default(),
        damaged: HashSet::new(),
        found: Verified::default(),
        tell,
    };
    look.at_tables().await?;
    look.totals = readable(db.totals(walk).await)?.unwrap_or_default();
    look.found.uploads = look.totals.uploads;
    look.at_pages().await?;
    look.at_files().await?;
    look.at_comments().await?;
    look.at_databases().await?;
    look.at_meanings().await?;
    look.at_keys(secret_key).await?;
    look.at_addresses(secret_key).await?;
    // What the sign-in provider is asked with belongs to no workspace.
    if workspace.is_none() {
        look.at_tokens_and_old_keys(secret_key).await?;
    }
    Ok(look.found)
}

/// Goes on with `None` after what cannot be read.
fn readable<T>(asked: Result<T, DbError>) -> Result<Option<T>, DbError> {
    match asked {
        Err(error) if is_unreadable(&error) => Ok(None),
        asked => asked.map(Some),
    }
}

/// How far somebody is who looks through all of it.
struct Look<'a, F> {
    db: &'a Db,
    walk: Walk,
    totals: Totals,
    /// The tables that cannot be read as a whole.
    damaged: HashSet<String>,
    found: Verified,
    tell: F,
}

impl<F: FnMut(News)> Look<'_, F> {
    /// The way through a table: by its keys, or around what cannot be read of it.
    fn through(&self, table: &str) -> Walk {
        if self.damaged.contains(table) {
            self.walk.by_block()
        } else {
            self.walk
        }
    }
}
