//! What a browser does with the frames of a page: it holds a document, keeps its own edits until they are
//! confirmed, and joins again with what it has. No socket is in here: see [`PageClient`](crate::PageClient).

use std::collections::{BTreeMap, VecDeque};

use anyhow::{Context as _, Result, bail, ensure};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Bytes;
use zettel_api::{BodyPoint, PageServerMessage};
use zettel_collab::frames::{ClientFrame, Join, ServerFrame};
use zettel_collab::{History, OriginalUpdate, StateVector};
use zettel_doc::blocks::write;
use zettel_doc::engine::lib0::Reader;
use zettel_doc::engine::{
    ApplyError, AwarenessEntry, AwarenessUpdate, ClientId, DocEngine as _, Edit, Node, NodePath,
    OctoEngine, Stored, TextRun,
};
use zettel_doc::schema::{DOC_SCHEMA_VERSION, engine_config};

use crate::fixtures::paragraph;

#[derive(Debug)]
pub struct Browser {
    pub client: ClientId,
    pub schema_version: u32,
    document: OctoEngine,
    /// Everything that is in the document, in the order in which it came.
    known: Vec<Bytes>,
    pub point: Option<BodyPoint>,
    /// Its own edits that are not confirmed. The first `sent` of them went out on this socket.
    unsettled: VecDeque<OriginalUpdate>,
    sent: usize,
    confirmed: u32,
    /// What the server said, but for the page itself.
    pub said: Vec<PageServerMessage>,
    /// Who else is on the page, by their client ids, as the server says it. `null` for somebody who has left.
    pub others: BTreeMap<u64, Value>,
    /// What the last document said about the point that this browser came with.
    pub history: Option<History>,
    /// How many entries of others came in.
    pub entries: usize,
}

impl Browser {
    /// Somebody opens the page, under a client id of 32 bits.
    pub fn new(client: u32) -> Result<Self> {
        let client = ClientId::new(client.into()).context("a client id")?;
        Ok(Self {
            client,
            schema_version: DOC_SCHEMA_VERSION,
            document: OctoEngine::create(client, engine_config())?,
            known: Vec::new(),
            point: None,
            unsettled: VecDeque::new(),
            sent: 0,
            confirmed: 0,
            said: Vec::new(),
            others: BTreeMap::new(),
            history: None,
            entries: 0,
        })
    }

    /// The first frame on a new socket.
    pub fn join(&mut self) -> Result<Bytes> {
        (self.sent, self.confirmed) = (0, 0);
        self.said.clear();
        let join = Join {
            schema_version: self.schema_version,
            client: self.client,
            point: self.point,
            state_vector: StateVector::new(self.document.state_vector()?.into()),
        };
        Ok(ClientFrame::Join(join).encode())
    }

    /// Every edit that this socket has not sent yet. Only after `ready`.
    pub fn unsent(&mut self) -> Vec<Bytes> {
        let updates = self.unsettled.iter().skip(self.sent).cloned();
        let frames = updates.map(|update| ClientFrame::Update(update).encode());
        let frames = frames.collect();
        self.sent = self.unsettled.len();
        frames
    }

    pub fn hear(&mut self, frame: &Bytes) -> Result<()> {
        match ServerFrame::decode(frame)? {
            ServerFrame::Awareness(update) => {
                for entry in update.entries {
                    let state = entry.state().unwrap_or("null");
                    let state = serde_json::from_str(state)?;
                    self.others.insert(entry.client().get(), state);
                }
            }
            ServerFrame::Message(message) => self.said.push(message),
            ServerFrame::Document(document) => {
                self.point = Some(document.through);
                self.history = Some(document.history);
                self.known.push(document.update.as_bytes().to_vec().into());
                self.load()?;
            }
            ServerFrame::Log(log) => {
                self.point = Some(log.through);
                ensure!(log.received >= self.confirmed, "it went back");
                for _ in self.confirmed..log.received {
                    ensure!(self.sent > 0, "more was confirmed than was sent");
                    self.unsettled.pop_front();
                    self.sent -= 1;
                }
                self.confirmed = log.received;
                for entry in &log.entries {
                    self.entries += 1;
                    self.apply(entry.as_bytes())?;
                }
            }
        }
        Ok(())
    }

    /// One update has structs of one client at most.
    fn apply(&mut self, update: &[u8]) -> Result<()> {
        let mut reader = Reader::new(update);
        let writer = if reader.uint()? == 0 {
            self.client
        } else {
            reader.uint()?;
            ClientId::new(reader.uint()?).context("a client id")?
        };
        match self.document.apply_update(update, writer) {
            Ok(_) => {}
            Err(ApplyError::Refused(refusal)) => bail!("an entry does not fit: {refusal}"),
            Err(ApplyError::Fault(fault)) => bail!("an entry breaks the document: {fault}"),
        }
        self.known.push(update.to_vec().into());
        Ok(())
    }

    fn load(&mut self) -> Result<()> {
        let stored = Stored {
            snapshot: None,
            log: self.known.iter().map(|update| &update[..]).collect(),
        };
        self.document = OctoEngine::load(self.client, &stored, engine_config())?;
        Ok(())
    }

    fn edit(&mut self, edit: &Edit) -> Result<()> {
        let update = self.document.edit(self.document.revision(), edit)?;
        let update = Bytes::from(update.context("it changes nothing")?);
        self.known.push(update.clone());
        self.unsettled.push_back(OriginalUpdate::new(update));
        Ok(())
    }

    /// Types a new paragraph at the top. It is one update.
    pub fn type_line(&mut self, line: &str) -> Result<()> {
        self.paste(&[line])
    }

    /// Puts so many paragraphs at the top, in one update.
    pub fn paste(&mut self, lines: &[&str]) -> Result<()> {
        let paragraphs: Vec<_> = lines.iter().map(|line| paragraph(line)).collect();
        self.edit(&Edit::Insert {
            parent: NodePath::ROOT,
            index: 0,
            nodes: write(&paragraphs)?,
        })
    }

    /// Deletes everything there is.
    pub fn clear(&mut self) -> Result<()> {
        let range = 0..self.lines()?.len();
        self.edit(&Edit::Replace {
            parent: NodePath::ROOT,
            range,
            nodes: Vec::new(),
        })
    }

    /// Deletes the first block. What others have typed into it meanwhile dies with it, and this browser does not
    /// know.
    ///
    /// # Errors
    ///
    /// Fails if there is no block.
    pub fn delete_first(&mut self) -> Result<()> {
        self.edit(&Edit::Replace {
            parent: NodePath::ROOT,
            range: 0..1,
            nodes: Vec::new(),
        })
    }

    /// Types at the start of the first block, which is a paragraph with text.
    pub fn type_into_first(&mut self, text: &str) -> Result<()> {
        self.type_into(0, text)
    }

    /// Types at the start of any block that is a paragraph with text.
    ///
    /// # Errors
    ///
    /// Fails if it is not.
    pub fn type_into(&mut self, block: usize, text: &str) -> Result<()> {
        self.edit(&Edit::ReplaceText {
            text: [block, 0].into(),
            range: 0..0,
            runs: vec![TextRun::new(text)],
        })
    }

    /// Has its last edit to send once more, as if it did not know that it arrived.
    pub fn repeat_last(&mut self) -> Result<()> {
        let last = self.known.last().context("it knows nothing")?;
        self.unsettled.push_back(OriginalUpdate::new(last.clone()));
        Ok(())
    }

    /// A frame that says where its cursor is. `clock` has to go up each time.
    ///
    /// # Errors
    ///
    /// Fails if a browser cannot say this.
    pub fn move_cursor(&self, clock: u64, cursor: &str) -> Result<Bytes> {
        let state = json!({ "cursor": cursor }).to_string();
        let entry = AwarenessEntry::new(self.client, clock, Some(state))?;
        let entries = vec![entry];
        Ok(ClientFrame::Awareness(AwarenessUpdate { entries }).encode())
    }

    /// How many of its edits it still has to send, or to hear of.
    pub fn unsettled(&self) -> usize {
        self.unsettled.len()
    }

    /// The text of each block, from the top.
    pub fn lines(&self) -> Result<Vec<String>> {
        lines(&self.document)
    }
}

/// The text of each element at the top.
pub fn lines(document: &OctoEngine) -> Result<Vec<String>> {
    let tree = document.tree()?;
    let blocks = tree.children.iter().filter_map(|node| match node {
        Node::Element(element) => Some(element),
        Node::Text(_) | Node::Foreign => None,
    });
    let texts = blocks.map(|block| {
        let runs = block.children.iter().flat_map(|node| match node {
            Node::Text(runs) => runs.as_slice(),
            Node::Element(_) | Node::Foreign => &[],
        });
        runs.map(|run| run.text.as_str()).collect()
    });
    Ok(texts.collect())
}
