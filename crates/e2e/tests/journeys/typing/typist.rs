//! Somebody who types on a page and does not stop, whatever happens to the server.

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use zettel_api::PageId;
use zettel_test_support::fixtures::Actor;
use zettel_test_support::page_client::Address;
use zettel_test_support::{Browser, PageClient};

/// As browsers do: what is typed within this time goes out together.
const BETWEEN_LINES: Duration = Duration::from_millis(8);

pub(crate) struct Typist {
    actor: Actor,
    at: Address,
    /// Everything they typed, in order.
    typed: Vec<String>,
    browser: Option<Browser>,
}

impl Typist {
    pub(crate) fn new(actor: &Actor, at: Address, client: u32) -> Result<Self> {
        Ok(Self {
            actor: actor.clone(),
            at,
            typed: Vec::new(),
            browser: Some(Browser::new(client)?),
        })
    }

    pub(crate) fn page(&self) -> PageId {
        self.at.page
    }

    /// From now on, the page is at another server.
    pub(crate) fn move_to(&mut self, server: SocketAddr) {
        self.at.server = server;
    }

    /// Comes to the page with what the browser has. It may be closed instead.
    pub(crate) async fn come(&mut self) -> Result<PageClient> {
        let browser = self.browser.take().context("the page is open")?;
        let mut open = PageClient::join(self.at, &self.actor, browser).await?;
        open.until(|open| open.level().is_some() || open.gone.is_some())
            .await?;
        open.send_all().await?;
        Ok(open)
    }

    pub(crate) fn leave(&mut self, open: PageClient) {
        self.browser = Some(open.browser);
    }

    /// The line that they type next: no other one has it.
    pub(crate) fn next_line(&self, open: &PageClient) -> String {
        format!("{} {}", open.browser.client.get(), self.typed.len())
    }

    pub(crate) async fn type_one(&mut self, open: &mut PageClient) -> Result<()> {
        let line = self.next_line(open);
        open.browser.type_line(&line)?;
        self.typed.push(line);
        // An error is a connection that has just ended, which is heard of next.
        let _ = open.send_all().await;
        Ok(())
    }

    /// Types until the connection ends, for whatever reason.
    pub(crate) async fn type_on(&mut self, mut open: PageClient) -> Result<()> {
        while open.gone.is_none() {
            self.type_one(&mut open).await?;
            open.listen(BETWEEN_LINES).await?;
        }
        self.leave(open);
        Ok(())
    }

    /// The same with pauses, in which a program that has to read the page first gets its turn. `usual` is what one
    /// write takes on this machine.
    pub(crate) async fn type_at_ease(
        &mut self,
        mut open: PageClient,
        usual: Duration,
    ) -> Result<()> {
        while open.gone.is_none() {
            self.type_one(&mut open).await?;
            open.listen((BETWEEN_LINES * 20).max(usual * 9)).await?;
        }
        self.leave(open);
        Ok(())
    }

    /// The lines of which the server has said that they are stored.
    pub(crate) fn confirmed(&self) -> &[String] {
        let browser = self.browser.as_ref();
        let unsettled = browser.map_or(self.typed.len(), Browser::unsettled);
        &self.typed[..self.typed.len() - unsettled]
    }

    pub(crate) fn typed(&self) -> &[String] {
        &self.typed
    }

    /// Comes back until everything is stored.
    pub(crate) async fn finish(&mut self) -> Result<()> {
        let mut open = self.come().await?;
        open.saved().await?;
        self.leave(open);
        Ok(())
    }
}

/// What somebody finds who has never been there.
pub(crate) async fn read(at: Address, actor: &Actor) -> Result<Vec<String>> {
    let reader = PageClient::open(at, actor, Browser::new(u32::MAX)?).await?;
    reader.browser.lines()
}

/// Fails unless each of these lines is on the page once.
pub(crate) fn expect_once<'a>(
    lines: &[String],
    expected: impl IntoIterator<Item = &'a String>,
) -> Result<()> {
    let mut found = BTreeSet::new();
    for line in lines {
        ensure!(found.insert(line), "{line:?} is there twice");
    }
    let missing: Vec<_> = expected
        .into_iter()
        .filter(|line| !found.contains(line))
        .collect();
    ensure!(missing.is_empty(), "missing: {missing:?}");
    Ok(())
}
