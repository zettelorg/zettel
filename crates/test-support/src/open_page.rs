//! A page that people have open: a real room with real documents, and no server around it.
//!
//! It gives a test what the database gets to save, and there is no other way to such a [`Batch`]. The test
//! is the saver: it takes each batch, stores it or not, and says how that ended.

use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context as _, ensure};
use zettel_api::{AccessLevel, DisplayName, PresentPerson, UserId};
use zettel_collab::frames::ClientFrame;
use zettel_collab::{
    Batch, BatchOutcome, EditTicket, Entering, Have, History, Input, OpenBody, OriginalUpdate,
    Output, PeerId, Plan, Policy, Reserve, Room, Settings, StateVector, StoredBody, StoredUpdate,
};
use zettel_doc::blocks::{read, write};
use zettel_doc::engine::{
    ClientId, DocEngine as _, Edit, MessageLimits, Node, NodePath, OctoEngine, Stored, TextRun,
};
use zettel_doc::schema::engine_config;

use crate::fixtures::paragraph;

/// The document that is stored like this, as one that writes under `client` has it.
///
/// # Errors
///
/// Fails if it cannot be read.
pub fn load(content: &StoredBody, client: ClientId) -> anyhow::Result<OctoEngine> {
    let stored = Stored {
        snapshot: content.snapshot.as_deref(),
        log: content.log.iter().map(StoredUpdate::as_bytes).collect(),
    };
    Ok(OctoEngine::load(client, &stored, engine_config())?)
}

/// The text of each block that is stored like this, from the top.
///
/// # Errors
///
/// Fails if it cannot be read.
pub fn lines(content: &StoredBody) -> anyhow::Result<Vec<String>> {
    let blocks = read(&load(content, ClientId::random())?.tree()?);
    let text = zettel_doc::blocks::SearchText::of(&blocks);
    Ok(text.to_stored().lines().map(str::to_owned).collect())
}

/// A page with its room, and those who have it open.
#[derive(Debug)]
pub struct OpenPage {
    room: Room<OctoEngine>,
    now: Instant,
    /// What was in the database when it was opened.
    content: StoredBody,
    /// What it said, but for frames.
    pub said: Vec<Output>,
}

/// A browser with the page. It has what was stored when the page was opened, and what it has typed since,
/// and hears of nobody else.
#[derive(Debug)]
pub struct Tab {
    peer: PeerId,
    pub client: ClientId,
    document: OctoEngine,
}

impl OpenPage {
    /// Opens the page that was read from the database.
    ///
    /// # Errors
    ///
    /// Fails if the document cannot be read.
    pub fn new(body: OpenBody) -> anyhow::Result<Self> {
        let content = body.content.clone();
        let settings = Settings {
            policy: Policy::default(),
            document: engine_config(),
            messages: MessageLimits::default(),
        };
        let now = Instant::now();
        Ok(Self {
            room: Room::open(body, ClientId::random(), settings, now)?,
            now,
            content,
            said: Vec::new(),
        })
    }

    /// Somebody opens the page to edit it, under a client id of 32 bits like those of browsers.
    ///
    /// # Errors
    ///
    /// Fails if the document cannot be read.
    pub fn join(&mut self, account: UserId, client: u32) -> anyhow::Result<Tab> {
        let client = ClientId::new(client.into()).context("a client id")?;
        let peer = PeerId(client.get());
        let document = load(&self.content, client)?;
        let name = DisplayName::try_from("Somebody".to_owned())?;
        self.input(Input::Reserve(Reserve {
            peer,
            client,
            person: PresentPerson::new(account, name),
            stored_owner: None,
        }));
        self.input(Input::Enter(Entering {
            peer,
            level: AccessLevel::Edit,
            have: Have::Document {
                state_vector: StateVector::new(document.state_vector()?.into()),
                history: History::NothingToSay,
            },
        }));
        Ok(Tab {
            peer,
            client,
            document,
        })
    }

    /// The server changes the page for a request of this account.
    pub fn edit_as_server(&mut self, author: UserId, plan: Plan) {
        let ticket = EditTicket(1);
        self.input(Input::Edit {
            plan,
            author,
            ticket,
        });
    }

    /// Closes the page of one of them.
    pub fn leave(&mut self, tab: &Tab) {
        self.input(Input::Leave(tab.peer));
    }

    /// Types a new paragraph at the top. It is one update.
    ///
    /// # Errors
    ///
    /// Fails if the edit cannot be made.
    pub fn type_line(&mut self, tab: &mut Tab, line: &str) -> anyhow::Result<()> {
        self.insert(tab, write(&[paragraph(line)])?)
    }

    /// Puts any nodes at the top, also such as no editor makes.
    ///
    /// # Errors
    ///
    /// Fails if the edit cannot be made.
    pub fn insert(&mut self, tab: &mut Tab, nodes: Vec<Node>) -> anyhow::Result<()> {
        let (parent, index) = (NodePath::ROOT, 0);
        let edit = Edit::Insert {
            parent,
            index,
            nodes,
        };
        self.edit(tab, &edit)
    }

    /// Types at the start of the first block, which is a paragraph with text.
    ///
    /// # Errors
    ///
    /// Fails if the edit cannot be made.
    pub fn type_into_first(&mut self, tab: &mut Tab, text: &str) -> anyhow::Result<()> {
        self.replace_in_first(tab, 0..0, vec![TextRun::new(text)])
    }

    /// Deletes some letters of the first block.
    ///
    /// # Errors
    ///
    /// Fails if the edit cannot be made.
    pub fn delete_in_first(&mut self, tab: &mut Tab, range: Range<usize>) -> anyhow::Result<()> {
        self.replace_in_first(tab, range, Vec::new())
    }

    fn replace_in_first(
        &mut self,
        tab: &mut Tab,
        range: Range<usize>,
        runs: Vec<TextRun>,
    ) -> anyhow::Result<()> {
        let text = [0, 0].into();
        self.edit(tab, &Edit::ReplaceText { text, range, runs })
    }

    /// Deletes the first block. What others have typed into it meanwhile dies with it, and this tab does not
    /// know.
    ///
    /// # Errors
    ///
    /// Fails if the edit cannot be made.
    pub fn delete_first(&mut self, tab: &mut Tab) -> anyhow::Result<()> {
        let (parent, nodes) = (NodePath::ROOT, Vec::new());
        self.edit(
            tab,
            &Edit::Replace {
                parent,
                range: 0..1,
                nodes,
            },
        )
    }

    fn edit(&mut self, tab: &mut Tab, edit: &Edit) -> anyhow::Result<()> {
        let is_closed =
            |said: &Output| matches!(said, Output::Close { peer, .. } if *peer == tab.peer);
        ensure!(
            !self.said.iter().any(is_closed),
            "the room has closed this tab: {:?}",
            self.said
        );
        let update = tab.document.edit(tab.document.revision(), edit)?;
        let update = OriginalUpdate::new(update.context("it changes nothing")?.into());
        self.input(Input::Frame {
            peer: tab.peer,
            frame: ClientFrame::Update(update).encode(),
        });
        Ok(())
    }

    /// Lets time pass, with everything that is due on the way.
    pub fn wait(&mut self, time: Duration) {
        let end = self.now + time;
        while let Some(deadline) = self.room.next_deadline().filter(|at| *at <= end) {
            self.now = deadline;
            self.input(Input::Deadline);
        }
        self.now = end;
    }

    /// The next batch to save.
    #[must_use]
    pub fn batch(&self) -> Option<Arc<Batch>> {
        self.room.slot().freeze(self.now)
    }

    /// Says how a save has ended.
    pub fn ended(&mut self, outcome: BatchOutcome) {
        self.input(Input::Saved(outcome));
    }

    /// Whether everything that was typed is known to be stored.
    #[must_use]
    pub fn is_saved(&self) -> bool {
        self.room.slot().is_empty()
    }

    /// Answers [`Output::Reload`].
    pub fn reload(&mut self, body: OpenBody) {
        self.content = body.content.clone();
        let client = ClientId::random();
        self.input(Input::Reloaded { body, client });
    }

    fn input(&mut self, input: Input) {
        let said = self.room.handle(input, self.now);
        let is_no_frame = |output: &Output| !matches!(output, Output::Send { .. });
        let said = said.into_iter().filter(is_no_frame);
        self.said.extend(said);
    }
}
