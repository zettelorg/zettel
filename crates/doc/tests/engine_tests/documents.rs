//! Short ways to make and compare documents.

use zettel_doc::engine::{
    AddedText, Applied, ApplyError, ClientId, Config, DocEngine, Edit, Element, Erased, Node,
    NodePath, OctoEngine, Pays, Refusal, Stored, TextRun, Tree,
};

pub(crate) fn config() -> Config {
    Config::new(["textBlock", "codeBlock", "tableCell", "tableHeader"]).with_marks_in([
        "textBlock",
        "tableCell",
        "tableHeader",
    ])
}

pub(crate) fn client(id: u64) -> ClientId {
    ClientId::new(id).unwrap()
}

/// Somebody who pays for so many looks at a document, and counts how often they were asked to.
pub(crate) struct Payer {
    has: usize,
    pub(crate) asked: usize,
}

impl Payer {
    pub(crate) fn with(has: usize) -> Self {
        Self { has, asked: 0 }
    }
}

impl Pays for Payer {
    fn look(&mut self) -> Option<()> {
        self.asked += 1;
        self.has = self.has.checked_sub(1)?;
        Some(())
    }
}

/// The letters that an update of this client adds to a page, when every look at the page is paid for.
pub(crate) fn added_text(page: &OctoEngine, update: &[u8], client: ClientId) -> Vec<AddedText> {
    page.added_text(update, client, &mut Payer::with(usize::MAX))
}

pub(crate) fn empty(id: u64) -> OctoEngine {
    OctoEngine::create(client(id), config()).unwrap()
}

pub(crate) fn loaded(snapshot: Option<&[u8]>, log: &[Vec<u8>]) -> OctoEngine {
    let log = log.iter().map(Vec::as_slice).collect();
    OctoEngine::load(ClientId::random(), &Stored { snapshot, log }, config()).unwrap()
}

/// The client that an update writes under, which a server knows from the connection. Anybody, if
/// it only deletes.
pub(crate) fn writer(update: &[u8]) -> ClientId {
    let mut numbers = update.iter().scan((0_u64, 0), |(number, shift), byte| {
        *number |= u64::from(byte & 0x7f).checked_shl(*shift).unwrap_or(0);
        *shift += 7;
        if *byte >= 0x80 {
            return Some(None);
        }
        let done = *number;
        (*number, *shift) = (0, 0);
        Some(Some(done))
    });
    let mut numbers = numbers.by_ref().flatten();
    // How many clients, how many structs, and then the first client.
    let id = match numbers.next() {
        Some(0) | None => None,
        Some(_) => numbers.nth(1),
    };
    id.and_then(ClientId::new).unwrap_or(client(4_000_000))
}

/// Applies what must be accepted.
pub(crate) fn apply(engine: &mut OctoEngine, update: &[u8]) -> Applied {
    engine.apply_update(update, writer(update)).unwrap()
}

/// What an ordinary update does.
pub(crate) fn changed() -> Applied {
    Applied::Changed {
        cleanup: None,
        unseen: Vec::new(),
        erased: Erased::default(),
    }
}

/// What an update does that brings nothing. It may delete once more what is dead.
pub(crate) fn is_unchanged(applied: &Applied) -> bool {
    match applied {
        Applied::Unchanged { .. } => true,
        Applied::Changed { .. } => false,
    }
}

pub(crate) fn refusal(engine: &mut OctoEngine, update: &[u8]) -> Refusal {
    match engine.apply_update(update, writer(update)) {
        Err(ApplyError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// Everything in the document.
pub(crate) fn everything(engine: &OctoEngine) -> Vec<u8> {
    engine.diff(&[0]).unwrap()
}

pub(crate) fn block(text: &str) -> Element {
    Element::new("textBlock").with_child(TextRun::new(text))
}

pub(crate) fn insert(engine: &mut OctoEngine, index: usize, nodes: Vec<Node>) -> Vec<u8> {
    let parent = NodePath::ROOT;
    let edit = Edit::Insert {
        parent,
        index,
        nodes,
    };
    engine.edit(engine.revision(), &edit).unwrap().unwrap()
}

pub(crate) fn elements(tree: &Tree) -> Vec<&Element> {
    let children = tree.children.iter();
    children
        .map(|node| match node {
            Node::Element(element) => element,
            Node::Text(_) | Node::Foreign => panic!("an element"),
        })
        .collect()
}
