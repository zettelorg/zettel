//! Open pages, and people on them who talk to the rooms as a socket does.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result, bail, ensure};
use axum::body::Bytes;
use tokio::time::timeout;
use zettel_api::{AccessLevel, BodyPoint, DisplayName, PageServerMessage, PresentPerson, UserId};
use zettel_collab::{
    CloseReason, EditRefused, Entering, Have, History, PeerId, Plan, Policy, Position, Reserve,
    StateVector,
};
use zettel_db::body::BodyRef;
use zettel_db::{ClientInfo, Db, SecretHash, SessionSecret};
use zettel_test_support::fixtures::{PageWorld, Tree, World};
use zettel_test_support::{Browser, TestDb};

use super::store::FakeStore;
use crate::collab::memory::Payer;
use crate::collab::outbox::{Mail, Outgoing, Signs, outbox};
use crate::collab::registry::Seat;
use crate::collab::room::{Enter, ToRoom};
use crate::collab::{Collab, Rooms, Setup};
use crate::{Cpu, Memory};

pub(super) const fn ms(number: u64) -> Duration {
    Duration::from_millis(number)
}

/// Longer than anything here takes, in a time that passes by itself.
const PATIENCE: Duration = Duration::from_secs(300);

/// A small server.
const MEMORY: Memory = Memory::from_mib(1024);

pub(super) struct Rig {
    pub(super) store: FakeStore,
    pub(super) collab: Collab,
    pub(super) bodies: Vec<BodyRef>,
}

impl Rig {
    /// So many empty pages.
    pub(super) async fn new(pages: usize) -> Result<Self> {
        Self::with_policy(pages, Policy::default()).await
    }

    pub(super) async fn with_policy(pages: usize, policy: Policy) -> Result<Self> {
        let setup = Setup::new(MEMORY);
        Self::with(pages, Setup { policy, ..setup }).await
    }

    /// The same on a server that may use so much memory.
    pub(super) async fn with_memory(pages: usize, memory: Memory) -> Result<Self> {
        Self::with(pages, Setup::new(memory)).await
    }

    async fn with(pages: usize, setup: Setup) -> Result<Self> {
        let bodies = bodies(pages).await?;
        // The database is not needed any more.
        tokio::time::pause();
        Ok(Self::start(FakeStore::new(), bodies, setup))
    }

    /// A server that starts now.
    fn start(store: FakeStore, bodies: Vec<BodyRef>, setup: Setup) -> Self {
        Self {
            collab: Collab::with(store.clone(), Cpu::with_cores(4), setup),
            store,
            bodies,
        }
    }

    /// Another one on the same database, without a word to the one before.
    pub(super) fn next_server(&self) -> Self {
        self.next_server_with(MEMORY)
    }

    pub(super) fn next_server_with(&self, memory: Memory) -> Self {
        let store = self.store.next_server();
        Self::start(store, self.bodies.clone(), Setup::new(memory))
    }

    pub(super) fn rooms(&self) -> &Arc<Rooms> {
        self.collab.rooms.as_ref().unwrap()
    }

    /// The server changes a page for somebody.
    pub(super) async fn edit(
        &self,
        body: BodyRef,
        author: UserId,
        plan: Plan,
    ) -> Result<BodyPoint, EditRefused> {
        self.collab.open(body, author).await?.edit(plan).await
    }

    /// Somebody new opens a page to edit it.
    pub(super) async fn open(&self, page: usize, client: u32) -> Result<Tab> {
        self.join(page, UserId::generate(), Browser::new(client)?)
            .await
    }

    /// Somebody comes, maybe with what they have from before.
    pub(super) async fn join(&self, page: usize, account: UserId, browser: Browser) -> Result<Tab> {
        let mut tab = self.reserve(page, account, browser).await?;
        tab.enter(everything()).await?;
        tab.until(|tab| tab.is_ready() || tab.closed.is_some())
            .await?;
        if let Some(why) = tab.closed {
            bail!("closed: {why:?}");
        }
        tab.send_all().await?;
        Ok(tab)
    }

    /// Only a place in the room.
    pub(super) async fn reserve(
        &self,
        page: usize,
        account: UserId,
        mut browser: Browser,
    ) -> Result<Tab> {
        browser.join()?;
        let rooms = self.rooms();
        let seat = rooms.seat(self.bodies[page], Some(account));
        let mut seat = seat.map_err(|why| anyhow::anyhow!("no room: {why:?}"))?;
        let opened = seat.opened().await;
        opened.map_err(|why| anyhow::anyhow!("the room is over: {why:?}"))?;
        let peer = PeerId(rooms.registry.next_id());
        let payer = Payer {
            workspace: self.bodies[page].workspace_id(),
            account: Some(account),
        };
        let (outbox, mail, signs) = outbox(rooms.pools.moving.clone(), payer);
        seat.leave_as(peer).await.unwrap();
        let name = DisplayName::try_from("Somebody".to_owned())?;
        let reserve = Reserve {
            peer,
            client: browser.client,
            person: PresentPerson::new(account, name),
            stored_owner: None,
        };
        seat.send(ToRoom::Reserve {
            reserve,
            outbox: Box::new(outbox),
        })
        .await
        .unwrap();
        Ok(Tab {
            browser,
            account,
            rooms: Arc::clone(rooms),
            payer,
            seat,
            peer,
            mail,
            signs,
            closed: None,
        })
    }
}

/// For somebody who has nothing of the page yet.
pub(super) fn everything() -> Have {
    Have::Document {
        state_vector: StateVector::new(vec![0].into()),
        history: History::NothingToSay,
    }
}

/// So many pages that somebody may open. Only the real database gives those out.
async fn bodies(pages: usize) -> Result<Vec<BodyRef>> {
    let test_db = TestDb::new().await?;
    let world = World::create(&test_db).await?;
    let tree = Tree::new(&test_db, &world.a);
    let top = PageWorld::create(&test_db, &world.a).await?.team.top();
    let db = Db::from_pool(test_db.pool().clone());
    let secret = SessionSecret::parse(&world.a.owner.session_token).context("not a secret")?;
    let caller = db
        .principal_by_session(&SecretHash::of(&secret), ClientInfo::default())
        .await?
        .context("no session")?;
    let scope = db.enter(&caller.into(), world.a.id).await?;
    let mut bodies = Vec::new();
    for number in 0..pages {
        let page = tree.page(top, &number.to_string()).await?;
        let access = db.page_access(&scope, page, AccessLevel::View).await?;
        bodies.push(access.body());
    }
    test_db.close().await?;
    Ok(bodies)
}

/// Somebody with a page open.
pub(super) struct Tab {
    pub(super) browser: Browser,
    pub(super) account: UserId,
    rooms: Arc<Rooms>,
    payer: Payer,
    seat: Seat,
    pub(super) peer: PeerId,
    mail: Mail,
    pub(super) signs: Signs,
    pub(super) closed: Option<CloseReason>,
}

impl Tab {
    pub(super) async fn enter(&self, have: Have) -> Result<()> {
        let entering = Entering {
            peer: self.peer,
            level: AccessLevel::Edit,
            have,
        };
        let enter = Enter {
            entering,
            room: None,
            turn: None,
        };
        self.say(ToRoom::Enter(Box::new(enter))).await
    }

    pub(super) async fn say(&self, letter: ToRoom) -> Result<()> {
        let sent = self.seat.send(letter).await;
        sent.map_err(|why| anyhow::anyhow!("the room is over: {why:?}"))
    }

    pub(super) fn is_ready(&self) -> bool {
        let mut said = self.browser.said.iter();
        said.any(|message| matches!(message, PageServerMessage::Ready { .. }))
    }

    /// Sends everything that this socket has not sent.
    pub(super) async fn send_all(&mut self) -> Result<()> {
        for frame in self.browser.unsent() {
            self.send(frame).await?;
        }
        Ok(())
    }

    pub(super) async fn send(&self, frame: Bytes) -> Result<()> {
        self.send_as(AccessLevel::Edit, frame).await
    }

    /// The same when nobody has told the room yet that this is all they may do now.
    pub(super) async fn send_as(&self, level: AccessLevel, frame: Bytes) -> Result<()> {
        let taken = self.rooms.take_in(self.payer, frame).await;
        let taken = taken.map_err(|why| anyhow::anyhow!("there is no room for it: {why:?}"))?;
        let peer = self.peer;
        self.say(ToRoom::Frame { peer, level, taken }).await
    }

    /// Types a line at the top, and sends it.
    pub(super) async fn write(&mut self, line: &str) -> Result<()> {
        self.browser.type_line(line)?;
        self.send_all().await
    }

    /// Hears the next thing. `false` when there is nothing more.
    async fn hear_one(&mut self) -> Result<bool> {
        match self.mail.next().await {
            Some(Outgoing::Frame(frame, _waits)) => self.browser.hear(&frame)?,
            Some(Outgoing::JoinGap) => {
                let point = self.browser.point.context("a gap without a point")?;
                self.enter(Have::Through(point)).await?;
            }
            Some(Outgoing::Close(why)) => self.closed = Some(why),
            None => {
                self.closed.get_or_insert(self.seat.end());
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Hears everything until something is so.
    pub(super) async fn until(&mut self, is_so: impl Fn(&Self) -> bool) -> Result<()> {
        let hearing = async {
            while !is_so(self) {
                let goes_on = self.hear_one().await?;
                ensure!(goes_on || is_so(self), "closed: {:?}", self.closed);
            }
            Ok(())
        };
        timeout(PATIENCE, hearing)
            .await
            .context("it never was so")?
    }

    /// Until everything that was typed is confirmed.
    pub(super) async fn saved(&mut self) -> Result<()> {
        self.until(|tab| tab.browser.unsettled() == 0).await
    }

    /// Until it is closed, with the reason.
    pub(super) async fn end(&mut self) -> Result<CloseReason> {
        self.until(|tab| tab.closed.is_some()).await?;
        self.closed.context("closed without a reason")
    }

    /// Hears everything that comes in this time.
    pub(super) async fn listen(&mut self, time: Duration) -> Result<()> {
        let hearing = async {
            while self.hear_one().await? {}
            anyhow::Ok(())
        };
        match timeout(time, hearing).await {
            Ok(ended) => ended,
            Err(_elapsed) => Ok(()),
        }
    }

    pub(super) fn lines(&self) -> Vec<String> {
        self.browser.lines().unwrap()
    }
}

/// How many entries a page has.
pub(super) fn stored(rig: &Rig, page: usize) -> usize {
    rig.store
        .page(rig.bodies[page].page_id(), |page| page.rows.len())
}

pub(super) fn point_of(rig: &Rig, page: usize) -> Position {
    let page = rig.bodies[page].page_id();
    rig.store
        .page(page, |page| Position::new(page.generation, page.last()))
}
