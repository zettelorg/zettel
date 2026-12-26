//! A page with its room, and what has to be on it.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result, bail, ensure};
use zettel_api::{BodyPoint, UserId};
use zettel_collab::{Batch, CatchUp, SaveResult, StoredBody};
use zettel_db::Db;
use zettel_db::body::{BodyRef, LogPage, Opened};
use zettel_test_support::TestDb;
use zettel_test_support::open_page::{OpenPage, Tab, lines};

use super::trace::Trace;
use super::{Dice, Server, again};
use crate::body::support::{end, fresh_client, whole};

/// Somebody who reads the log from where they are.
struct Reader {
    content: StoredBody,
    at: BodyPoint,
}

pub(super) struct Page {
    pub(super) body: BodyRef,
    accounts: [UserId; 2],
    pub(super) open: OpenPage,
    tabs: [Tab; 2],
    /// What the first block says, while nobody has done anything with the page as they opened it.
    first: Option<String>,
    /// The room has read the page again. Its sockets are closed, and it only saves what it has.
    pub(super) is_ending: bool,
    /// Words that this room has got and nobody has called saved.
    unsaved: BTreeSet<String>,
    /// Words of rows that were called saved, by whichever server.
    saved: BTreeSet<String>,
    /// Words that somebody has deleted who had seen them. They may be there or not.
    deleted: BTreeSet<String>,
    reader: Option<Reader>,
    words: u32,
}

impl Page {
    pub(super) async fn open(
        server: &Server,
        body: BodyRef,
        accounts: [UserId; 2],
        trace: &Trace,
    ) -> Result<Self> {
        let (open, tabs, first) = open(server, body, accounts, trace).await?;
        Ok(Self {
            body,
            accounts,
            open,
            tabs,
            first,
            is_ending: false,
            unsaved: BTreeSet::new(),
            saved: BTreeSet::new(),
            deleted: BTreeSet::new(),
            reader: None,
            words: 0,
        })
    }

    /// The room is gone with what it has not saved, and another one opens.
    pub(super) async fn open_again(&mut self, server: &Server, trace: &Trace) -> Result<()> {
        (self.open, self.tabs, self.first) = open(server, self.body, self.accounts, trace).await?;
        self.is_ending = false;
        self.unsaved.clear();
        Ok(())
    }

    pub(super) fn name(&self) -> String {
        name(self.body)
    }

    /// Whether the room has nothing left to save, and still nobody has called some words saved: it has refused
    /// them, and closed the socket.
    pub(super) fn has_refused(&self) -> bool {
        !self.is_ending && self.open.is_saved() && !self.unsaved.is_empty()
    }

    fn word(&mut self) -> String {
        self.words += 1;
        let word = format!("<{}>", self.words);
        self.unsaved.insert(word.clone());
        word
    }

    /// One or both type something. `true`: a text has died unseen.
    ///
    /// # Errors
    ///
    /// The room has closed one of the sockets.
    pub(super) fn edit(&mut self, dice: &mut Dice, unseen: u64, trace: &Trace) -> Result<bool> {
        if self.is_ending {
            return Ok(false);
        }
        let first = self.first.take().filter(|_| dice.percent(unseen));
        let Some(first) = first else {
            for _ in 0..=dice.below(3) {
                let (word, who) = (self.word(), dice.index(2));
                trace.say(format!("{}: {who} types {word}", self.name()));
                self.open.type_line(&mut self.tabs[who], &word)?;
            }
            return Ok(false);
        };
        let (word, is_deleted) = (self.word(), dice.percent(80));
        trace.say(format!(
            "{}: 1 types {word} into {first:?}, which 0 deletes: {is_deleted}",
            self.name()
        ));
        self.open.type_into_first(&mut self.tabs[1], &word)?;
        if is_deleted {
            self.open.delete_first(&mut self.tabs[0])?;
            let seen = first.split_inclusive('>').map(str::to_owned);
            self.deleted.extend(seen);
        }
        Ok(is_deleted)
    }

    pub(super) fn ended(&mut self, batch: &Arc<Batch>, result: SaveResult, trace: &Trace) {
        trace.say(format!(
            "{}: {result:?}, {} rows from {:?}, notes {:?}",
            self.name(),
            batch.rows().count(),
            batch.first(),
            batch.notes().collect::<Vec<_>>()
        ));
        if result == SaveResult::Saved {
            self.saved.extend(self.unsaved.extract_if(.., |word| {
                let mut rows = batch.rows().map(|row| row.update.as_bytes());
                rows.any(|bytes| has(bytes, word))
            }));
        }
        self.open.ended(batch.ended(result));
    }

    /// Compares the page and its notes with what is known.
    ///
    /// They are read one after the other, and a commit that was late can come between. So a fault has to be there
    /// for a while.
    pub(super) async fn check(&self, test_db: &TestDb, direct: &Db) -> Result<()> {
        let mut fault = String::new();
        for _ in 0..30 {
            let text = again(async || text(self.body, test_db, direct).await).await?;
            let count = |word: &&String| text.matches(word.as_str()).count();
            let has_to_be = self.saved.difference(&self.deleted);
            let lost: Vec<_> = has_to_be.filter(|word| count(word) == 0).collect();
            let twice: Vec<_> = self.saved.iter().filter(|word| count(word) > 1).collect();
            if lost.is_empty() && twice.is_empty() {
                return Ok(());
            }
            fault = format!(
                "{}: lost {lost:?}, twice {twice:?}, in {text:?}",
                self.name()
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        bail!(fault)
    }

    /// Somebody who was there before reads on, as a socket does for a browser that comes back.
    pub(super) async fn catch_up(&mut self, direct: &Db) -> Result<&'static str> {
        let read = async || again(async || Ok(whole(direct.read_body(&self.body).await?)?)).await;
        let now = read().await?;
        let fresh = Reader {
            at: end(&now).into(),
            content: now.content,
        };
        let Some(mut reader) = self.reader.replace(fresh) else {
            return Ok("read the document");
        };
        let view = again(async || Ok(direct.log_view(&self.body, &reader.at).await?)).await?;
        let view = view.context("no such page")?;
        let CatchUp::After(mut after) = view.catch_up(Some(reader.at)) else {
            return Ok("read the document");
        };
        let generation = now.body.generation;
        loop {
            let part = async || Ok(direct.log_after(&self.body, generation, after).await?);
            match again(part).await? {
                LogPage::Entries { updates, last } => {
                    reader.content.log.extend(updates);
                    after = last.seq;
                }
                LogPage::End => break,
                LogPage::Hole => return Ok("found a hole"),
            }
        }
        // A commit may have landed meanwhile.
        let now = read().await?;
        if after == now.last.seq && generation == now.body.generation {
            let (theirs, ours) = (lines(&reader.content)?, lines(&now.content)?);
            ensure!(
                theirs == ours,
                "a reader has {theirs:?}, and it is {ours:?}"
            );
        }
        Ok("caught up")
    }
}

fn has(bytes: &[u8], word: &str) -> bool {
    let mut windows = bytes.windows(word.len());
    windows.any(|window| window == word.as_bytes())
}

pub(super) fn name(body: BodyRef) -> String {
    let id = body.page_id().0.to_string();
    id.chars().skip(30).collect()
}

async fn open(
    server: &Server,
    body: BodyRef,
    accounts: [UserId; 2],
    trace: &Trace,
) -> Result<(OpenPage, [Tab; 2], Option<String>)> {
    let started = &server.started;
    let opened = async || Ok(started.db.open_body(&started.writer, &body).await?);
    let opened = whole(again(opened).await?)?;
    let lines = lines(&opened.content)?;
    trace.say(format!(
        "{}: opened at {:?} with {lines:?}, notes {:?}",
        name(body),
        opened.last.seq,
        opened.notes
    ));
    let mut open = OpenPage::new(opened)?;
    let [one, two] = accounts;
    let tabs = [
        open.join(one, fresh_client())?,
        open.join(two, fresh_client())?,
    ];
    Ok((open, tabs, lines.into_iter().next()))
}

/// Everything that is kept of a page.
async fn text(body: BodyRef, test_db: &TestDb, direct: &Db) -> Result<String> {
    let read = match direct.read_body(&body).await? {
        Opened::Body(read) => read,
        Opened::Damaged(damaged) => bail!("{damaged:?}"),
        Opened::Gone => bail!("the page is gone"),
    };
    let notes = "SELECT convert_from(n.text, 'UTF8')
                   FROM page_doc_unseen n JOIN page_doc d USING (workspace_id, page_id, generation)
                  WHERE n.page_id = $1::uuid";
    let notes = test_db
        .texts(notes, &[&body.page_id().0.to_string()])
        .await?;
    let mut text = lines(&read.content)?;
    text.extend(notes.into_iter().flatten());
    Ok(text.join("\n"))
}
