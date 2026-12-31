//! Turning the metadata into a [`NoteTree`]: first each entry for itself, as they come, and then all of them from the
//! top to the bottom.

use std::collections::{HashMap, HashSet};
use std::io::Read;

use super::details::{Budget, Texts};
use super::draft::{Draft, DraftKind, DraftNote, Drafter, Nameless};
use super::index::small;
use super::stream::{self, Broken, Children, Go, Head};
use super::{
    AttachmentId, AttachmentIndex, ClonePlacement, MetaError, Note, NoteId, NoteIndex, NoteTree,
    NoteType, PathTarget, RejectedNote, RejectedProblem,
};
use crate::archive::{EntryDir, EntryPath};
use crate::limits::Limits;
use crate::listed::Listed;
use crate::text::shorten;
use crate::warning::{MAX_WARNINGS, NoteWarning, Warning};

/// How many levels of notes a tree has at most. Nobody goes further down by hand, and whatever shows such a tree would
/// have to be made for it.
pub(crate) const MAX_LEVELS: usize = 62;

/// Reads the metadata. `share` gives the path itself for one that somebody has already, so that it is there once.
pub(super) fn read(
    from: &mut dyn Read,
    limits: &Limits,
    share: &dyn Fn(&EntryPath) -> Option<EntryPath>,
) -> Result<NoteTree, Broken> {
    let mut drafter = Drafter {
        budget: Budget::new(limits.max_held_bytes),
        max_title_chars: limits.max_title_chars,
    };
    let mut drafts: Vec<Option<Draft>> = Vec::new();
    let head = stream::read(from, limits.max_notes, &mut |entry| {
        let draft = drafter.draft(&entry)?;
        if drafts.len() <= entry.number {
            drafts.resize_with(entry.number + 1, || None);
        }
        if let Some(place) = drafts.get_mut(entry.number) {
            *place = Some(draft);
        }
        Ok(Go::On)
    })?;
    let app_version = check(&head)?;
    let census = census(&drafts);
    let mut builder = Builder::new(drafts.len(), drafter.budget, limits, share);
    for (number, draft) in drafts.into_iter().enumerate() {
        builder.entry(number, draft)?;
    }
    Ok(builder.finish(app_version, census))
}

/// Whether this is an export at all. Returns the version of the program that wrote it.
fn check(head: &Head) -> Result<Option<String>, MetaError> {
    match head.format_version.as_deref() {
        Some("2") => {}
        version => {
            let found = shorten(version.unwrap_or("none"));
            return Err(MetaError::UnsupportedVersion { found });
        }
    }
    if !head.has_files {
        return Err(MetaError::NotAnExport);
    }
    let version = head.app_version.as_deref();
    let version = version.and_then(|version| serde_json::from_str::<String>(version).ok());
    let version = version.filter(|version| !version.is_empty());
    Ok(version.map(|version| shorten(&version)))
}

/// How many notes there are: every entry that is not a clone, and one for each clone whose original is missing.
///
/// The report promises that every note is either importable or skipped. Counting the lists that the builder makes could
/// not show that it has missed one, so this looks at the entries themselves.
fn census(drafts: &[Option<Draft>]) -> usize {
    let (mut entries, mut originals, mut clones) = (0, HashSet::new(), HashSet::new());
    for draft in drafts.iter().flatten() {
        match &draft.kind {
            DraftKind::Malformed | DraftKind::Extra => {}
            DraftKind::Nameless(_) => entries += 1,
            DraftKind::Note(draft) if draft.is_clone => {
                clones.insert(&draft.note.id);
            }
            DraftKind::Note(draft) => {
                entries += 1;
                originals.insert(&draft.note.id);
            }
        }
    }
    entries + clones.difference(&originals).count()
}

/// Where an entry is in the tree.
#[derive(Debug, Clone, Default)]
struct Place {
    /// The nearest real note above it.
    parent: Option<NoteId>,
    /// How many notes there are above it.
    level: usize,
    /// Whether the parent is another one than in the export, because there are too many levels.
    is_too_deep: bool,
    directory: EntryDir,
    /// The title of the entry directly above it, if that is not a note that can have children.
    unusable_parent: Option<String>,
}

/// A clone, before it is known whether its original exists.
struct Clone {
    placement: ClonePlacement,
    title: Box<str>,
    note_type: NoteType,
    path: Option<EntryPath>,
}

struct Builder<'s> {
    budget: Budget,
    max_bytes: usize,
    max_title_chars: usize,
    share: &'s dyn Fn(&EntryPath) -> Option<EntryPath>,
    /// Where the entries below each one go that is open, by its number.
    open: Vec<(u32, Place)>,
    notes: Vec<Note>,
    clones: Vec<Clone>,
    rejected: Vec<RejectedNote>,
    warnings: Listed<NoteWarning>,
    note_index: HashMap<NoteId, NoteIndex>,
    path_index: HashMap<EntryPath, PathTarget>,
    attachment_index: HashMap<AttachmentId, AttachmentIndex>,
    /// Files that already belong to a note or an attachment. Letting many share one would make a
    /// small archive expensive to import.
    claimed: HashSet<EntryPath>,
}

impl<'s> Builder<'s> {
    fn new(
        entries: usize,
        budget: Budget,
        limits: &Limits,
        share: &'s dyn Fn(&EntryPath) -> Option<EntryPath>,
    ) -> Self {
        Self {
            budget,
            max_bytes: limits.max_held_bytes,
            max_title_chars: limits.max_title_chars,
            share,
            open: Vec::new(),
            // One for each entry would be too many if few of them are notes, so the rest goes again.
            notes: Vec::with_capacity(entries),
            clones: Vec::new(),
            rejected: Vec::new(),
            warnings: Listed::default(),
            note_index: HashMap::new(),
            path_index: HashMap::new(),
            attachment_index: HashMap::new(),
            claimed: HashSet::new(),
        }
    }

    /// Adds the next entry. Those above it were added before, and those below it come right after it.
    fn entry(&mut self, number: usize, draft: Option<Draft>) -> Result<(), MetaError> {
        let above = draft.as_ref().and_then(|draft| draft.parent);
        while self
            .open
            .last()
            .is_some_and(|(open, _)| Some(*open) != above)
        {
            self.open.pop();
        }
        let place = self.open.last();
        let place = place.map(|(_, place)| place.clone()).unwrap_or_default();
        let Some(Draft { children, kind, .. }) = draft else {
            self.warn(place.parent, Warning::MalformedEntry);
            return Ok(());
        };
        let below = match kind {
            DraftKind::Extra => return Ok(()),
            DraftKind::Malformed => {
                self.warn(place.parent, Warning::MalformedEntry);
                return Ok(());
            }
            DraftKind::Nameless(entry) => self.nameless(*entry, place),
            DraftKind::Note(note) => self.add(note, &place)?,
        };
        match children {
            Children::None => {}
            Children::Malformed => self.warn(below.parent, Warning::MalformedChildren),
            Children::Some => self.open.push((small(number), below)),
        }
        Ok(())
    }

    fn warn(&mut self, note: Option<NoteId>, warning: Warning) {
        let is_loss = warning.loss().is_some();
        let warning = NoteWarning { note, warning };
        match is_loss {
            true => self.warnings.keep(warning),
            false => self.warnings.push(warning, MAX_WARNINGS),
        }
    }

    fn warn_all(&mut self, note: &NoteId, warnings: Vec<Warning>) {
        for warning in warnings {
            self.warn(Some(note.clone()), warning);
        }
    }

    /// An entry that is no note, and the place of its children.
    fn nameless(&mut self, entry: Nameless, place: Place) -> Place {
        // What is wrong with the name of a folder is only said about notes.
        let folder = entry.folder_name.as_deref();
        let directory = folder.and_then(|name| place.directory.child(name).ok());
        let directory = directory.unwrap_or_else(|| place.directory.clone());
        let below = place.below_unusable(&entry.title, directory);
        self.rejected.push(RejectedNote {
            id: entry.id,
            title: entry.title,
            note_type: entry.note_type,
            parent: place.parent,
            problem: RejectedProblem::InvalidId,
        });
        below
    }

    /// Adds one note and returns the place of its children. They go under a real note only:
    /// hanging them under a clone could form a cycle.
    fn add(&mut self, mut draft: DraftNote, place: &Place) -> Result<Place, MetaError> {
        let mut texts = Texts::new(self.max_title_chars);
        for warning in std::mem::take(&mut draft.warnings) {
            texts.warn(warning);
        }
        let directory = child_directory(&draft, &place.directory, &mut texts);
        self.budget.give_back(draft.names_bytes());
        let id = draft.note.id.clone();
        if draft.is_clone {
            let below = place.below_unusable(&draft.note.title, directory);
            self.add_clone(draft, place, &mut texts)?;
            self.warn_all(&id, texts.into_warnings());
            return Ok(below);
        }
        if self.note_index.contains_key(&id) {
            return Ok(self.reject(*draft.note, place, directory, RejectedProblem::DuplicateId));
        }
        let data_file = self.file(draft.file_name.as_deref(), &place.directory, &mut texts)?;
        if let Some(path) = &data_file
            && !self.claimed.insert(path.clone())
        {
            return Ok(self.reject(*draft.note, place, directory, RejectedProblem::SharedFile));
        }
        draft.note.data_file = data_file;
        self.add_note(draft, place, &mut texts)?;
        self.warn_all(&id, texts.into_warnings());
        Ok(place.below(id, directory))
    }

    fn reject(
        &mut self,
        note: Note,
        place: &Place,
        directory: EntryDir,
        problem: RejectedProblem,
    ) -> Place {
        let below = place.below_unusable(&note.title, directory);
        self.rejected.push(RejectedNote {
            id: note.id.to_string(),
            title: note.title,
            note_type: note.note_type,
            parent: place.parent.clone(),
            problem,
        });
        below
    }

    fn add_clone(
        &mut self,
        draft: DraftNote,
        place: &Place,
        texts: &mut Texts,
    ) -> Result<(), MetaError> {
        let path = self.file(draft.file_name.as_deref(), &place.directory, texts)?;
        let note = *draft.note;
        self.clones.push(Clone {
            placement: ClonePlacement {
                note: note.id,
                parent: place.parent.clone(),
                prefix: note.prefix,
            },
            title: note.title,
            note_type: note.note_type,
            path,
        });
        Ok(())
    }

    fn add_note(
        &mut self,
        draft: DraftNote,
        place: &Place,
        texts: &mut Texts,
    ) -> Result<(), MetaError> {
        if let Some(title) = &place.unusable_parent {
            let title = title.clone();
            texts.warn(Warning::ParentUnusable { title });
        }
        if place.is_too_deep {
            texts.warn(Warning::NestedTooDeep);
        }
        let index = NoteIndex::after(&self.notes);
        let mut note = draft.note;
        // Links to a folder-only note can only name its folder.
        let folder = draft.folder_name.as_deref();
        let folder = folder.and_then(|name| place.directory.file(name).ok());
        let folder = folder.map(|folder| self.path(folder)).transpose()?;
        for path in [&note.data_file, &folder].into_iter().flatten() {
            self.path_index
                .entry(path.clone())
                .or_insert(PathTarget::Note(index));
        }
        let files = draft.attachment_files.into_iter().enumerate();
        for (attachment, (position, name)) in note.attachments.iter_mut().zip(files) {
            let position = index.attachment(position);
            attachment.data_file =
                self.attached(name.as_deref(), &place.directory, position, texts)?;
            self.attachment_index
                .entry(attachment.id.clone())
                .or_insert(position);
        }
        note.parent.clone_from(&place.parent);
        if let Some(name) = draft.file_name.filter(|_| note.data_file.is_none()) {
            let oddities = note.oddities.get_or_insert_default();
            oddities.unusable_file = Some(shorten(&name).into());
        }
        self.note_index.insert(note.id.clone(), index);
        self.notes.push(*note);
        Ok(())
    }

    /// The path of this name in a directory, if it is a usable one.
    fn file(
        &mut self,
        name: Option<&str>,
        directory: &EntryDir,
        texts: &mut Texts,
    ) -> Result<Option<EntryPath>, MetaError> {
        let Some(name) = name else {
            return Ok(None);
        };
        match directory.file(name) {
            Ok(path) => self.path(path).map(Some),
            Err(problem) => {
                texts.file_problem(name, problem);
                Ok(None)
            }
        }
    }

    /// Every path repeats the folders above it, so deep trees multiply them.
    fn path(&mut self, path: EntryPath) -> Result<EntryPath, MetaError> {
        if let Some(known) = (self.share)(&path) {
            return Ok(known);
        }
        self.budget.text(path.as_str())?;
        Ok(path)
    }

    /// The file of an attachment.
    fn attached(
        &mut self,
        name: Option<&str>,
        directory: &EntryDir,
        position: AttachmentIndex,
        texts: &mut Texts,
    ) -> Result<Option<EntryPath>, MetaError> {
        let file = self.file(name, directory, texts)?;
        let Some(path) = file else {
            return Ok(None);
        };
        if !self.claimed.insert(path.clone()) {
            let name = shorten(path.as_str());
            texts.warn(Warning::SharedFile { name });
            return Ok(None);
        }
        self.path_index
            .entry(path.clone())
            .or_insert(PathTarget::Attachment(position));
        Ok(Some(path))
    }

    fn finish(mut self, app_version: Option<String>, census: usize) -> NoteTree {
        let clones = self.settle_clones();
        self.notes.shrink_to_fit();
        NoteTree {
            app_version,
            notes: self.notes,
            clones,
            rejected: self.rejected,
            warnings: self.warnings,
            census,
            held_bytes: self.max_bytes - self.budget.left(),
            note_index: self.note_index,
            path_index: self.path_index,
            attachment_index: self.attachment_index,
        }
    }

    /// Ties clones to their originals. One whose original is missing is a note in its own right,
    /// so it is reported as such, once however many placements it has.
    fn settle_clones(&mut self) -> Vec<ClonePlacement> {
        let mut placements = Vec::new();
        let mut orphans = HashSet::new();
        // An entry that was rejected for another reason still accounts for its clones.
        let accounted: HashSet<String> = self.rejected.iter().map(|note| note.id.clone()).collect();
        for clone in std::mem::take(&mut self.clones) {
            let note = &clone.placement.note;
            if let Some(index) = self.note_index.get(note) {
                if let Some(path) = clone.path {
                    let target = PathTarget::Note(*index);
                    self.path_index.entry(path).or_insert(target);
                }
                placements.push(clone.placement);
            } else if !accounted.contains(note.as_str()) && orphans.insert(note.clone()) {
                self.rejected.push(RejectedNote {
                    id: note.to_string(),
                    title: clone.title,
                    note_type: clone.note_type,
                    parent: clone.placement.parent,
                    problem: RejectedProblem::CloneWithoutOriginal,
                });
            }
        }
        placements
    }
}

impl Place {
    /// The place of the children of the note `id`, which is here. If they were one level too many, they go beside it.
    fn below(&self, id: NoteId, directory: EntryDir) -> Self {
        let is_too_deep = self.level + 1 >= MAX_LEVELS;
        Self {
            parent: match is_too_deep {
                true => self.parent.clone(),
                false => Some(id),
            },
            level: self.level + usize::from(!is_too_deep),
            is_too_deep,
            directory,
            unusable_parent: None,
        }
    }

    /// The place of children whose parent entry cannot have any.
    fn below_unusable(&self, title: &str, directory: EntryDir) -> Self {
        Self {
            directory,
            unusable_parent: Some(shorten(title)),
            ..self.clone()
        }
    }
}

/// Where the children's files are: the entry's own folder, or its parent's if it has none.
fn child_directory(note: &DraftNote, directory: &EntryDir, texts: &mut Texts) -> EntryDir {
    let Some(name) = note.folder_name.as_deref() else {
        return directory.clone();
    };
    directory.child(name).unwrap_or_else(|problem| {
        texts.file_problem(name, problem);
        directory.clone()
    })
}
