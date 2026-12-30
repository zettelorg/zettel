//! The engine on top of `y-octo`. Nothing outside this directory names that crate.

mod anchors;
mod children;
mod convert;
mod load;
mod range;
mod read;
mod text;
mod unseen;
mod withdraw;
mod write;
mod writing;

use std::any::Any as Payload;
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, PoisonError};

use y_octo::{
    CommitEvent, Doc, DocOptions, JwstCodecResult, OrderRange, ReadLimits, StateVector,
    Subscription, Update, XMLFragment, merge_updates_v1,
};

use super::clocks::Clocks;
use super::error::{
    ApplyError, DiffError, EditError, EditRefusal, Fault, LoadError, Refusal, SnapshotError,
};
use super::graves::Graves;
use super::nodes::Nodes;
use super::order::{Known, News, Stop, check};
use super::places::Places;
use super::ranges::{Ranges, union};
use super::size::SizeBudget;
use super::snapshot::{Snapshot, Stored};
use super::tree::Revision;
use super::unseen::{AddedText, Erased, UnseenText, added_text};
use super::update::{ROOT, UpdateScan, scan};
use super::written::Written;
use super::{
    Applied, ClientId, Config, DocEngine, Edit, Pays, RangeLimit, TextPlace, TextRange, Tree,
};

/// Steps of work for each allowed struct when an update is put in place, y-octo's own ratio. It
/// ends crafted updates in which every struct conflicts with every other.
const STEPS_PER_STRUCT: usize = 32;

/// Nesting inside one attribute value, the same as the scan allows.
const MAX_VALUE_DEPTH: usize = 32;

impl ClientId {
    /// An id nobody else has: 53 random bits.
    #[must_use]
    pub fn random() -> Self {
        // y-octo draws from the ids JavaScript can hold, so there always is one.
        Self::new(y_octo::random_client_id()).unwrap_or_else(Self::random)
    }
}

/// What the document reported after a change.
#[derive(Debug)]
struct Commit {
    /// Made by this engine, not by a peer's update.
    is_own: bool,
    update: Vec<u8>,
    /// Everything that is not there any more.
    deleted: Ranges,
}

/// What an update did, as far as the document and its text go.
#[derive(Debug)]
struct Done {
    is_change: bool,
    /// The updates by the engine that tidy up.
    cleanup: Vec<Vec<u8>>,
    unseen: Vec<UnseenText>,
    erased: Erased,
}

impl Commit {
    fn new(event: &CommitEvent) -> Self {
        let ranges =
            |(client, ranges): (&u64, &OrderRange)| (*client, ranges.into_iter().collect());
        Self {
            is_own: event.local,
            update: event.update.clone(),
            deleted: event.deleted.iter().map(ranges).collect(),
        }
    }

    /// All that `update`, which made this commit, has deleted or brought in vain.
    fn dead(self, update: &[u8]) -> Result<Ranges, Fault> {
        // Mostly the document makes of an update just what it is.
        if self.update == update {
            return Ok(self.deleted);
        }
        let applied = scan_own(&self.update)?;
        let deleted = self.deleted.into_iter();
        let deleted = deleted.flat_map(|(client, ranges)| {
            let ranges = ranges.into_iter();
            ranges.map(move |range| (client, range))
        });
        Ok(union(deleted.chain(applied.garbage())))
    }
}

/// A [`DocEngine`] built on `y-octo`.
#[derive(Debug)]
pub struct OctoEngine {
    doc: Doc,
    root: XMLFragment,
    config: Config,
    commits: Arc<Mutex<Vec<Commit>>>,
    /// Fills `commits` for as long as it lives.
    subscription: Option<Subscription>,
    size: SizeBudget,
    clocks: Clocks,
    /// The clocks when it was loaded.
    loaded: Clocks,
    nodes: Nodes,
    /// Found when somebody first adds an element next to one that has long been deleted.
    places: Option<Places>,
    graves: Graves,
    revision: Revision,
    is_broken: bool,
}

/// Runs a call into y-octo and catches a panic, which must not take other pages down. After some
/// crafted updates it does panic, in builds with debug assertions.
fn contained<T>(call: impl FnOnce() -> T) -> Result<T, Fault> {
    // The document is given up after a panic, so nobody sees what it left half done.
    catch_unwind(AssertUnwindSafe(call)).map_err(|payload| Fault::Panicked(message(&*payload)))
}

fn message(payload: &(dyn Payload + Send)) -> String {
    let text = payload.downcast_ref::<&str>().copied();
    let text = text.or_else(|| payload.downcast_ref::<String>().map(String::as_str));
    text.unwrap_or("no message").to_owned()
}

/// The same for calls that can fail, where any failure is a fault.
fn sound<T>(call: impl FnOnce() -> JwstCodecResult<T>) -> Result<T, Fault> {
    contained(call)?.map_err(|error| Fault::Failed(error.to_string()))
}

fn read_limits(bytes: usize, structs: usize) -> ReadLimits {
    ReadLimits {
        max_input_bytes: bytes,
        max_structs: structs,
        max_any_depth: MAX_VALUE_DEPTH,
        max_content_bytes: bytes,
        // A page that has too many must still load. What a peer sends has one.
        max_clients: usize::MAX,
        ..ReadLimits::default()
    }
}

impl DocEngine for OctoEngine {
    fn load(client: ClientId, stored: &Stored<'_>, config: Config) -> Result<Self, LoadError> {
        let options = DocOptions::from_identity(client.get(), String::new());
        let mut engine = Self::empty(options, config)?;
        engine.load_stored(stored)?;
        Ok(engine)
    }

    fn apply_update(&mut self, update: &[u8], writer: ClientId) -> Result<Applied, ApplyError> {
        self.check_usable()?;
        let found = self.look_through(update, writer)?;
        if found.is_empty() {
            let erased = Erased::default();
            return Ok(Applied::Unchanged { erased });
        }
        let news = self.check_fits(&found, update.len())?;
        let limits = &self.config.limits;
        let limits = read_limits(limits.update_bytes, limits.update_structs);
        let decoded = contained(|| Update::decode_v1_with_limits(update, &limits))?
            .map_err(|error| Refusal::Undecodable(error.to_string()))?;

        let applied = self.apply_decoded(decoded, update, &found, news);
        self.is_broken = applied.is_err();
        Ok(applied?)
    }

    fn added_text(&self, update: &[u8], client: ClientId, pays: &mut dyn Pays) -> Vec<AddedText> {
        let found = scan(update, self.config.limits.update_structs);
        let page = unseen::Before(&self.doc);
        let added = found.map(|found| added_text(&found, &self.clocks, client, &page, pays));
        added.unwrap_or_default()
    }

    fn clients(&self) -> usize {
        self.clocks.clients()
    }

    fn state_vector(&self) -> Result<Vec<u8>, Fault> {
        self.check_usable()?;
        sound(|| self.doc.get_state_vector().encode_v1())
    }

    fn diff(&self, state_vector: &[u8]) -> Result<Vec<u8>, DiffError> {
        self.check_usable()?;
        let known = contained(|| StateVector::decode_v1(state_vector))?
            .map_err(|error| DiffError::StateVector(error.to_string()))?;
        Ok(sound(|| self.doc.encode_state_as_update_v1(&known))?)
    }

    fn encode_snapshot(&self) -> Result<Snapshot, SnapshotError> {
        self.check_usable()?;
        let bytes = sound(|| self.doc.encode_update_v1())?;
        Snapshot::prove(self, bytes, &self.config, |live, copy| {
            let layout = |engine: &Self| contained(|| read::layout(&engine.root));
            Ok(layout(live)? == layout(copy)?)
        })
    }

    fn revision(&self) -> Revision {
        self.revision
    }

    fn tree(&self) -> Result<Tree, Fault> {
        self.check_usable()?;
        Ok(Tree {
            children: sound(|| read::children(&self.doc, &self.root))?,
            revision: self.revision,
        })
    }

    fn text_to_mark(&self, range: &TextRange, most: RangeLimit) -> Result<Vec<String>, EditError> {
        self.check_usable()?;
        let holders = &self.config.mark_holders;
        let text = contained(|| range::text_to_mark(&self.doc, &self.root, range, most, holders))??;
        Ok(text)
    }

    fn range_between(
        &self,
        at: Revision,
        places: &Range<TextPlace>,
    ) -> Result<TextRange, EditError> {
        self.check_usable()?;
        if at != self.revision {
            return Err(EditRefusal::Outdated.into());
        }
        contained(|| anchors::range_between(&self.root, places))?
    }

    fn edit(&mut self, at: Revision, edit: &Edit) -> Result<Option<Vec<u8>>, EditError> {
        self.check_usable()?;
        if edit.depends_on_paths() && at != self.revision {
            return Err(EditRefusal::Outdated.into());
        }
        let plan = contained(|| write::plan(&self.doc, &self.root, edit, &self.config))??;
        self.check_growth(plan.weight())?;
        let update = self.carry_out(plan);
        self.is_broken = update.is_err();
        Ok(update?)
    }

    fn withdraw(
        &mut self,
        text: &Written,
        letters: &[Range<u64>],
    ) -> Result<Option<Vec<u8>>, Fault> {
        self.take_back(text, letters)
    }
}

impl Drop for OctoEngine {
    /// A document in which y-octo has panicked panics again when it is dropped, which would end
    /// the task that was about to load the page anew.
    fn drop(&mut self) {
        let empty = DocOptions::from_identity(0, String::new()).build();
        let doc = std::mem::replace(&mut self.doc, empty);
        let _ = contained(|| drop(doc));
    }
}

impl OctoEngine {
    fn empty(options: DocOptions, config: Config) -> Result<Self, Fault> {
        let doc = options.build();
        Ok(Self {
            root: sound(|| doc.get_or_create_xml_fragment(ROOT))?,
            doc,
            commits: Arc::default(),
            subscription: None,
            size: SizeBudget::new(config.limits.document_bytes),
            clocks: Clocks::default(),
            loaded: Clocks::default(),
            nodes: Nodes::default(),
            places: None,
            graves: Graves::default(),
            revision: Revision::next(),
            is_broken: false,
            config,
        })
    }

    fn check_usable(&self) -> Result<(), Fault> {
        if self.is_broken {
            Err(Fault::Unusable)
        } else {
            Ok(())
        }
    }

    /// Turns away what can be told from the bytes alone.
    fn look_through<'u>(
        &self,
        update: &'u [u8],
        writer: ClientId,
    ) -> Result<UpdateScan<'u>, Refusal> {
        let limits = &self.config.limits;
        let (bytes, max) = (update.len(), limits.update_bytes);
        if bytes > max {
            return Err(Refusal::UpdateTooLarge { bytes, max });
        }
        let found = scan(update, limits.update_structs)?;
        let mut clients = found.sections.iter().map(|section| section.client);
        match clients.find(|client| *client != writer.get()) {
            Some(client) => Err(Refusal::OtherClient { client }),
            None => Ok(found),
        }
    }

    /// Turns away what does not fit this document.
    fn check_fits(&mut self, found: &UpdateScan<'_>, bytes: usize) -> Result<News, ApplyError> {
        let news = self.check_order(found)?;
        self.check_clients(&news.clocks)?;
        // Deleting is always allowed, or a full document could not be emptied. And what the document has
        // already needs no room: whoever sends it again wants to hear that it is stored.
        let news_bytes = found.bytes_new_to(&self.clocks, bytes);
        if news_bytes > 0 && !self.has_room(news_bytes)? {
            let max = self.config.limits.document_bytes;
            return Err(Refusal::DocumentTooLarge { max }.into());
        }
        self.check_children(found, &news.nodes)?;
        Ok(news)
    }

    fn check_order(&mut self, found: &UpdateScan<'_>) -> Result<News, ApplyError> {
        let mut news = check(found, self.known());
        if matches!(news, Err(Stop::NeedsPlaces)) {
            let bytes = sound(|| self.doc.encode_update_v1())?;
            self.places = Some(Places::of_document(&scan_own(&bytes)?));
            news = check(found, self.known());
        }
        news.map_err(|stop| match stop {
            Stop::Refused(refusal) => refusal.into(),
            Stop::NeedsPlaces => {
                Fault::Failed("the places in the document are not known".to_owned()).into()
            }
        })
    }

    fn known(&self) -> Known<'_> {
        Known {
            clocks: &self.clocks,
            loaded: &self.loaded,
            nodes: &self.nodes,
            places: self.places.as_ref(),
            nesting: self.config.limits.nesting,
        }
    }

    /// Whether whoever writes in `news` is known, or there is room for one more.
    fn check_clients(&self, news: &Clocks) -> Result<(), Refusal> {
        let max = self.config.limits.clients;
        if news.is_new_to(&self.clocks) && self.clocks.clients() >= max {
            return Err(Refusal::TooManyClients { max });
        }
        Ok(())
    }

    fn apply_decoded(
        &mut self,
        decoded: Update,
        update: &[u8],
        found: &UpdateScan<'_>,
        news: News,
    ) -> Result<Applied, Fault> {
        let done = self.integrate(decoded, update, found, news)?;
        let (unseen, erased) = (done.unseen, done.erased);
        if !done.is_change {
            return Ok(Applied::Unchanged { erased });
        }
        let cleanup = merged(done.cleanup)?;
        let cleanup_bytes = cleanup.as_ref().map_or(0, Vec::len);
        self.size.grow(
            update.len() + cleanup_bytes,
            found.changes() + cleanup_bytes,
        );
        self.check_size()?;
        self.revision = Revision::next();
        Ok(Applied::Changed {
            cleanup,
            unseen,
            erased,
        })
    }

    /// Puts an update into the document, and notes everything that it tells.
    fn integrate(
        &mut self,
        decoded: Update,
        update: &[u8],
        found: &UpdateScan<'_>,
        news: News,
    ) -> Result<Done, Fault> {
        let named = found.deletions();
        let mut unseen = self.bury(&named)?;
        sound(|| self.doc.apply_update(decoded))?;
        self.check_nothing_waits()?;

        let (own, by_peer): (Vec<_>, Vec<_>) = self
            .take_commits()
            .into_iter()
            .partition(|commit| commit.is_own);
        let is_change = !own.is_empty() || !by_peer.is_empty();
        let mut dead = Ranges::new();
        for commit in by_peer {
            dead = commit.dead(update)?;
        }
        let erased = Erased::find(&named, &dead, &self.clocks);
        unseen.extend(self.take_note(found, news, &dead));
        Ok(Done {
            is_change,
            cleanup: own.into_iter().map(|commit| commit.update).collect(),
            unseen,
            erased,
        })
    }

    /// Notes where everything is that is about to be deleted. Returns the text that nobody has
    /// named among it.
    fn bury(&mut self, named: &Ranges) -> Result<Vec<UnseenText>, Fault> {
        let named = self.graves.named_first(named);
        let (root, nodes, graves) = (&self.root, &self.nodes, &mut self.graves);
        contained(|| unseen::dying_text(root, &named, nodes, graves))
    }

    /// What the engine underneath holds back would be stored, and break the document of whoever
    /// writes what it waits for.
    fn check_nothing_waits(&self) -> Result<(), Fault> {
        if contained(|| self.doc.has_pending_updates())? {
            let reason = "something in it waits for an update that is not there";
            return Err(Fault::Failed(reason.to_owned()));
        }
        Ok(())
    }

    /// Takes note of an update that is in the document now. Returns the text that it brought for
    /// places that are gone, where `dead` is all that is not there any more.
    fn take_note(&mut self, found: &UpdateScan<'_>, news: News, dead: &Ranges) -> Vec<UnseenText> {
        self.graves.follow(found, &self.clocks);
        self.nodes.append(news.nodes);
        let (graves, clocks, nodes) = (&self.graves, &self.clocks, &self.nodes);
        let late = graves.text_that_came_too_late(found, dead, clocks, nodes);
        self.clocks.append(&news.clocks);
        late
    }

    /// Whether an edit that adds about `weight` bytes is allowed. One that only deletes always is.
    fn check_growth(&mut self, weight: usize) -> Result<(), EditError> {
        if weight == 0 {
            return Ok(());
        }
        if !self.has_room(weight)? {
            let max = self.config.limits.document_bytes;
            return Err(EditRefusal::DocumentTooLarge { max }.into());
        }
        let mut own = Clocks::default();
        own.raise(contained(|| self.doc.client())?, 1);
        if self.check_clients(&own).is_err() {
            let max = self.config.limits.clients;
            return Err(EditRefusal::TooManyClients { max }.into());
        }
        Ok(())
    }

    fn has_room(&mut self, bytes: usize) -> Result<bool, Fault> {
        let size = &mut self.size;
        size.has_room(bytes, || encoded_len(&self.doc))
    }

    fn check_size(&mut self) -> Result<(), Fault> {
        let size = &mut self.size;
        if size.is_bearable(|| encoded_len(&self.doc))? {
            return Ok(());
        }
        let max = self.config.limits.document_bytes;
        Err(Fault::DocumentTooLarge { max })
    }

    fn take_commits(&self) -> Vec<Commit> {
        std::mem::take(&mut *self.commits.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn carry_out(&mut self, plan: write::Plan<'_>) -> Result<Option<Vec<u8>>, Fault> {
        let deleted = contained(|| plan.deleted_nodes())?;
        self.bury(&deleted)?;
        sound(|| plan.carry_out(&self.doc, &self.config.text_holders))?;
        self.take_own_update()
    }

    /// The update of the edit that was just made.
    fn take_own_update(&mut self) -> Result<Option<Vec<u8>>, Fault> {
        let commits = self.take_commits();
        let update = merged(commits.into_iter().map(|commit| commit.update).collect())?;
        if let Some(update) = &update {
            self.note_own(update)?;
            self.check_size()?;
            self.revision = Revision::next();
        }
        Ok(update)
    }

    /// Notes what an edit wrote.
    fn note_own(&mut self, update: &[u8]) -> Result<(), Fault> {
        let found = scan_own(update)?;
        self.size.grow(update.len(), found.changes());
        match self.check_order(&found) {
            Ok(news) => {
                self.take_note(&found, news, &Ranges::new());
                Ok(())
            }
            // It is next to something of a crafted update that is not where it seemed to be.
            Err(ApplyError::Refused(_)) => self.look_anew(),
            Err(ApplyError::Fault(fault)) => Err(fault),
        }
    }
}

fn encoded_len(doc: &Doc) -> Result<usize, Fault> {
    Ok(sound(|| doc.encode_update_v1())?.len())
}

/// Looks through bytes that the engine underneath wrote, so an error in them is a fault.
fn scan_own(bytes: &[u8]) -> Result<UpdateScan<'_>, Fault> {
    scan(bytes, usize::MAX).map_err(|error| Fault::Failed(error.to_string()))
}

/// One update that does what `updates` do. An edit makes two when the engine cleans up after it.
fn merged(mut updates: Vec<Vec<u8>>) -> Result<Option<Vec<u8>>, Fault> {
    if updates.len() < 2 {
        return Ok(updates.pop());
    }
    sound(|| merge_updates_v1(&updates)?.encode_v1()).map(Some)
}

#[cfg(test)]
mod tests;
