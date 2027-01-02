//! A folder of Markdown in a ZIP: notes that any program can have written, or a vault of Obsidian. [`Vault::dialect`] says
//! which of the two it is, and the person who imports it is not asked.
//!
//! A folder is a page with everything in it below. The note that belongs to it is its text: `Trip.md` beside the folder
//! `Trip`, or `index.md`, `README.md` or `Trip.md` in it.
//!
//! **Such a note has no id.** What it is known by later is its path in the folder that was packed ([`Leaf::id`]), and two
//! folders can have the same paths. So [`Leaf::sum`] goes along, and whoever compares two imports can see whether they are of
//! one folder: `existing_cte!` in `zettel-db` says how.

mod canvas;
mod dates;
mod find;
mod front;
mod names;
mod said;
mod text;
mod tree;

use std::collections::HashMap;
use std::fmt;
use std::io::{ErrorKind, Read, Seek, Write};
use std::sync::Arc;

use time::OffsetDateTime;
use zettel_api::{OtherName, PageEdit, PageTitle};
use zettel_doc::markdown::{Address, Dialect, glance, weigh_markdown};

use self::canvas::{PER_BYTE, cards};
use self::dates::{are_told, of_archive};
use self::front::split;
use self::names::Names;
pub(crate) use self::names::folded;
use self::said::Said;
use self::tree::Plan;
use crate::archive::{Archive, ArchiveError, EntryPath, IgnoredEntry};
use crate::error::ImportError;
use crate::limits::Limits;
use crate::tree::MetaError;
use crate::zettel::{Lack, lack_of};

pub(crate) use self::text::decoded;

pub use self::canvas::Card;
pub use self::front::{Front, Property, Value};
pub use self::tree::{Kind, Leaf};

/// The folder that every vault of Obsidian has, with its settings.
const OF_OBSIDIAN: &str = ".obsidian";

/// What systems put beside files. No hidden file is a note, whether its name begins with a dot or not.
const OF_SYSTEMS: [&str; 3] = ["__MACOSX", "Thumbs.db", "desktop.ini"];

/// A file of a vault that is no note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultFile {
    /// Where its bytes are.
    pub entry: EntryPath,
    /// What it is known by: see [`Leaf::id`].
    pub id: String,
}

impl VaultFile {
    /// Whether a page can show it, by the end of its name.
    #[must_use]
    pub fn is_picture(&self) -> bool {
        const PICTURES: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "avif", "bmp", "svg"];
        let ending = self.entry.file_name().rsplit_once('.');
        ending.is_some_and(|(_, ending)| PICTURES.iter().any(|it| ending.eq_ignore_ascii_case(it)))
    }
}

/// What an address leads to in a vault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Thing {
    /// By its place among [`Vault::leaves`].
    Page(usize),
    /// By its place among [`Vault::files`].
    File(usize),
}

/// What is in a note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Written {
    Note {
        /// Those that the page says nowhere else, or all of it if nobody can read it.
        front: Front,
        text: String,
        /// A few of its letters could not be read.
        is_damaged: bool,
    },
    Canvas(Vec<Card>),
}

/// A folder of Markdown whose archive has been vetted, with what each note says of itself.
#[derive(Debug)]
pub struct Vault<R> {
    archive: Archive<R>,
    dialect: Dialect,
    leaves: Vec<Leaf>,
    files: Vec<VaultFile>,
    loose: Leaf,
    /// Every path that is not hidden, sorted, and what is there. Without the one folder around all of them.
    paths: Vec<EntryPath>,
    root: usize,
    things: Vec<Thing>,
    names: Names,
    /// The pages of the folders, by their paths.
    folders: HashMap<String, usize>,
    hidden: usize,
    most_of_note: u64,
    held_bytes: usize,
    now: OffsetDateTime,
}

/// The page of the files that are in no folder with a page.
fn loose_files() -> Leaf {
    Leaf {
        id: tree::id(""),
        kind: Kind::Files,
        title: PageTitle::nearest("Files"),
        other_names: Vec::new(),
        tags: Vec::new(),
        times: None,
        parent: None,
        is_too_deep: false,
        sum: None,
        note: None,
        folder: Arc::from(""),
        files: Vec::new(),
    }
}

/// Counts what is kept of an archive.
#[derive(Debug)]
pub(crate) struct Held {
    bytes: usize,
    most: usize,
}

impl Held {
    pub(crate) fn within(most: usize) -> Self {
        Self { bytes: 0, most }
    }

    pub(crate) fn bytes(&self) -> usize {
        self.bytes
    }

    pub(crate) fn add(&mut self, bytes: usize) -> Result<(), MetaError> {
        self.bytes = self.bytes.saturating_add(bytes);
        match self.bytes > self.most {
            true => Err(MetaError::TooManyDetails),
            false => Ok(()),
        }
    }

    pub(crate) fn left(&self) -> usize {
        self.most.saturating_sub(self.bytes)
    }
}

pub(crate) fn is_hidden(path: &str) -> bool {
    // `..` is the way out of a folder.
    let begins_so = |name: &str| name.starts_with('.') && !name.trim_matches('.').is_empty();
    let is_hidden = |name: &str| begins_so(name) || OF_SYSTEMS.contains(&name);
    path.split('/').any(is_hidden)
}

/// Whether a file is a note of Markdown.
pub(crate) fn is_note(path: &str) -> bool {
    !is_hidden(path) && tree::kind_of(path) == Some(Kind::Note)
}

/// How long the folder is that all of these are in, with its stroke. 0 if there is none.
fn root_of(paths: &[EntryPath]) -> usize {
    let first = paths.first().and_then(|path| path.as_str().split_once('/'));
    let Some((folder, _)) = first else {
        return 0;
    };
    let is_in = |path: &EntryPath| {
        let rest = path.as_str().strip_prefix(folder);
        rest.is_some_and(|rest| rest.starts_with('/'))
    };
    match paths.iter().all(is_in) {
        true => folder.len() + 1,
        false => 0,
    }
}

/// What the time is, and whether somebody still waits.
#[derive(Clone, Copy)]
pub struct Asked<'a> {
    /// No note was made after it.
    pub now: OffsetDateTime,
    /// It is asked between two notes, because nothing can end this from outside.
    pub is_over: &'a dyn Fn() -> bool,
}

impl fmt::Debug for Asked<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Asked")
            .field("now", &self.now)
            .finish_non_exhaustive()
    }
}

impl Asked<'_> {
    pub(crate) fn go_on(&self) -> Result<(), ArchiveError> {
        match (self.is_over)() {
            true => Err(ArchiveError::Read(ErrorKind::Interrupted.into())),
            false => Ok(()),
        }
    }
}

/// What a look at a note has found.
struct Glanced {
    said: Said,
    /// The files that it shows if it is plain Markdown, and if it is a note of Obsidian, where an address can be a name.
    files: [Vec<usize>; 2],
    /// Whether it names something that is there in the way of Obsidian.
    names_notes: bool,
}

impl<R: Read + Seek> Vault<R> {
    /// Reads what the notes of an archive that was vetted say of themselves.
    ///
    /// # Errors
    ///
    /// [`ImportError::Meta`] if there are more notes, folders and names than the limits allow, and [`ImportError::Archive`]
    /// if the archive can no longer be read, or nobody waits for this any more.
    pub fn of(archive: Archive<R>, limits: &Limits, asked: Asked<'_>) -> Result<Self, ImportError> {
        let most = limits.max_held_bytes.saturating_sub(archive.held_bytes());
        let mut held = Held::within(most);
        let is_obsidian =
            |path: &EntryPath| path.as_str().split('/').any(|name| name == OF_OBSIDIAN);
        let has_settings = archive.paths().any(is_obsidian);
        let paths: Vec<EntryPath> = (archive.paths())
            .filter(|path| !is_hidden(path.as_str()))
            .cloned()
            .collect();
        let hidden = archive.paths().count() - paths.len();
        let names = paths
            .iter()
            .map(|path| Names::PER_PATH + 2 * path.as_str().len());
        held.add(names.sum())?;
        let root = root_of(&paths);
        let inner = |path: &EntryPath| path.as_str().get(root..).unwrap_or_default().to_owned();
        let inner: Vec<String> = paths.iter().map(inner).collect();
        let mut plan = Plan::of(&inner, &mut held)?;
        let names = Names::of(inner.iter().map(String::as_str));
        let mut vault = Self {
            dialect: Dialect::Markdown,
            leaves: Vec::new(),
            files: Vec::new(),
            loose: loose_files(),
            things: std::mem::take(&mut plan.things),
            folders: std::mem::take(&mut plan.folders),
            names,
            paths,
            root,
            hidden,
            most_of_note: limits.max_body_bytes,
            held_bytes: 0,
            now: asked.now,
            archive,
        };
        let mut said = Vec::with_capacity(plan.leaves.len());
        let mut shown = [HashMap::new(), HashMap::new()];
        let mut is_vault = has_settings;
        for leaf in &plan.leaves {
            asked.go_on()?;
            let mut of_note = Said::default();
            let entry = leaf.note.and_then(|at| vault.paths.get(at)).cloned();
            if let Some(entry) = entry
                && let Some(found) = vault.glanced(&entry, leaf, held.left())?
            {
                is_vault |= found.names_notes;
                for (shown, files) in shown.iter_mut().zip(found.files) {
                    for file in files {
                        shown.entry(file).or_insert(said.len());
                    }
                }
                held.add(found.said.bytes())?;
                of_note = found.said;
            }
            said.push(of_note);
        }
        let [of_markdown, of_obsidian] = shown;
        let shown = match is_vault {
            true => of_obsidian,
            false => of_markdown,
        };
        if is_vault {
            vault.dialect = Dialect::Obsidian;
        }
        asked.go_on()?;
        vault.finish(plan, said, &shown, held)
    }

    /// `None` if nobody can read the note, or it is too much for this: it is read once more for its page, and what is wrong is said then.
    fn glanced(
        &mut self,
        entry: &EntryPath,
        leaf: &tree::Planned,
        room: usize,
    ) -> Result<Option<Glanced>, ImportError> {
        if leaf.kind != Kind::Note {
            return Ok(None);
        }
        let text = match self.text(entry, room) {
            Ok(Some((text, _))) => text,
            Ok(None) | Err(ImportError::NoRoom { .. }) => return Ok(None),
            Err(error) => return Err(error),
        };
        let (front, body) = split(&text);
        let mut said = Said::default();
        if let Front::Properties(properties) = front {
            said.read(properties, self.now);
        }
        if weigh_markdown(body) > room {
            let (files, names_notes) = (Default::default(), false);
            return Ok(Some(Glanced {
                said,
                files,
                names_notes,
            }));
        }
        let found = glance(body);
        let (mut files, mut names_notes) = (<[Vec<usize>; 2]>::default(), false);
        for address in found.addresses() {
            let is_name = matches!(address, Address::Name(_));
            for (files, is_vault) in files.iter_mut().zip([false, true]) {
                // Double brackets are only text in plain Markdown.
                if is_name && !is_vault {
                    continue;
                }
                let leads = self.find(&leaf.folder, address, is_vault);
                names_notes |= leads.is_some() && is_name;
                if let Some(Thing::File(file)) = leads {
                    files.push(file);
                }
            }
        }
        said.heading = found.heading;
        said.tags_in_text = found.tags;
        Ok(Some(Glanced {
            said,
            files,
            names_notes,
        }))
    }

    /// The text of a file, and whether some of it is damaged. `None` if it cannot be read.
    fn text(
        &mut self,
        entry: &EntryPath,
        room: usize,
    ) -> Result<Option<(String, bool)>, ImportError> {
        let size = self.archive.size_of(entry).unwrap_or_default();
        let needs = usize::try_from(size)
            .unwrap_or(usize::MAX)
            .saturating_mul(4);
        if size <= self.most_of_note && needs > room {
            return Err(ImportError::NoRoom { needs });
        }
        match self.archive.read(entry, self.most_of_note) {
            Ok(bytes) => Ok(Some(decoded(bytes))),
            Err(ArchiveError::EntryTooLarge { .. }) => Ok(None),
            Err(error) => match lack_of(error)? {
                Lack::Gone | Lack::Damaged | Lack::UnknownPacking | Lack::TooLarge => Ok(None),
            },
        }
    }

    /// What is in a note, within so much memory. `None` if it has no text, or none that can be read: [`Leaf::note`] says
    /// whether it should have one.
    ///
    /// # Errors
    ///
    /// [`ImportError::NoRoom`], or [`ImportError::Archive`] if the archive can no longer be read.
    pub fn written(&mut self, place: usize, room: usize) -> Result<Option<Written>, ImportError> {
        let leaf = self.leaves.get(place);
        let Some((kind, entry)) = leaf.and_then(|leaf| Some((leaf.kind, leaf.note.clone()?)))
        else {
            return Ok(None);
        };
        let Some((text, is_damaged)) = self.text(&entry, room)? else {
            return Ok(None);
        };
        if kind == Kind::Canvas {
            let needs = text.len().saturating_mul(PER_BYTE);
            return match needs > room {
                true => Err(ImportError::NoRoom { needs }),
                false => Ok(cards(&text).map(Written::Canvas)),
            };
        }
        let (front, body) = split(&text);
        let front = match front {
            Front::Properties(properties) => {
                let rest = Said::default().read(properties, self.now);
                match rest.is_empty() {
                    true => Front::None,
                    false => Front::Properties(rest),
                }
            }
            front @ (Front::None | Front::Source { .. }) => front,
        };
        Ok(Some(Written::Note {
            front,
            text: body.to_owned(),
            is_damaged,
        }))
    }

    /// Streams a file into `out` and returns its size.
    ///
    /// # Errors
    /// See [`Archive::copy_to`]. On an error, what was already written must be discarded.
    pub fn copy_file(
        &mut self,
        entry: &EntryPath,
        out: &mut impl Write,
    ) -> Result<u64, ArchiveError> {
        self.archive.copy_to(entry, out)
    }
}

impl<R> Vault<R> {
    fn finish(
        mut self,
        plan: Plan,
        said: Vec<Said>,
        shown: &HashMap<usize, usize>,
        mut held: Held,
    ) -> Result<Self, ImportError> {
        let is_vault = self.dialect == Dialect::Obsidian;
        let changed = |planned: &tree::Planned| {
            let entry = self.paths.get(planned.note?)?;
            self.archive.modified(entry)
        };
        let notes = plan.leaves.iter().filter(|leaf| leaf.note.is_some());
        let are_told = are_told(notes.map(changed));
        for (planned, said) in plan.leaves.iter().zip(said) {
            let of_archive = of_archive(changed(planned).filter(|_| are_told));
            let edited = said.changed.or(of_archive).or(said.made).or(said.date);
            // It cannot be when it was made if the note was changed before it.
            let date = said.date.filter(|date| Some(*date) <= edited);
            let made = said.made.or(date).or(edited);
            let heading = said
                .heading
                .filter(|_| !is_vault)
                .map(|it| PageTitle::nearest(&it));
            let heading = heading.filter(|it| !it.as_str().is_empty());
            let name = PageTitle::nearest(&planned.name);
            let title = said.title.or(heading).unwrap_or_else(|| name.clone());
            let mut other_names = said.aliases;
            // Whoever looks for a note looks for the name of its file, and it is all that tells `2026-01-05` from
            // `2026-01-06` if both begin with "Notes".
            let has_name = |known: &str| folded(known) == folded(name.as_str());
            other_names.dedup();
            other_names.truncate(PageEdit::MAX_OTHER_NAMES);
            if !has_name(title.as_str()) && !other_names.iter().any(|it| has_name(it.as_str())) {
                // An alias that has to go for it is still among the properties on the page.
                other_names.truncate(PageEdit::MAX_OTHER_NAMES - 1);
                other_names.extend(OtherName::try_from(name.as_str().to_owned()).ok());
            }
            let mut tags = said.tags;
            if is_vault {
                tags.extend(said.tags_in_text);
            }
            let note = planned.note.and_then(|at| self.paths.get(at)).cloned();
            self.leaves.push(Leaf {
                id: planned.id.clone(),
                kind: planned.kind,
                title,
                other_names,
                tags,
                times: made.zip(edited),
                parent: planned.parent,
                is_too_deep: planned.is_too_deep,
                sum: note.as_ref().and_then(|note| self.archive.sum(note)),
                note,
                folder: planned.folder.clone(),
                files: Vec::new(),
            });
        }
        for (at, owner) in &plan.files {
            let Some(entry) = self.paths.get(*at).cloned() else {
                continue;
            };
            let file = self.files.len();
            let id = tree::id(entry.as_str().get(self.root..).unwrap_or_default());
            held.add(size_of::<VaultFile>() + id.len())?;
            self.files.push(VaultFile { entry, id });
            // It belongs to its folder, or to the first note that shows it. What nobody shows nobody would know of.
            let owner = owner.as_ref().or_else(|| shown.get(&file)).copied();
            let leaf = owner.and_then(|owner| self.leaves.get_mut(owner));
            leaf.unwrap_or(&mut self.loose).files.push(file);
        }
        self.held_bytes = held.bytes;
        Ok(self)
    }

    /// The archive that the notes came in.
    #[must_use]
    pub fn archive(&self) -> &Archive<R> {
        &self.archive
    }

    /// How long a note can be. A longer one goes on its page as a file.
    #[must_use]
    pub fn most_of_note(&self) -> u64 {
        self.most_of_note
    }

    /// Whose Markdown the notes are.
    #[must_use]
    pub fn dialect(&self) -> Dialect {
        self.dialect
    }

    /// The page of the files that no note shows and that are in no folder with a page. There may be none.
    #[must_use]
    pub fn loose(&self) -> &Leaf {
        &self.loose
    }

    /// Every other page, parents before children and siblings in their order.
    #[must_use]
    pub fn leaves(&self) -> &[Leaf] {
        &self.leaves
    }

    #[must_use]
    pub fn files(&self) -> &[VaultFile] {
        &self.files
    }

    /// The file with these bytes, if it is no note.
    #[must_use]
    pub fn file_at(&self, entry: &EntryPath) -> Option<&VaultFile> {
        match self.things.get(self.paths.binary_search(entry).ok()?)? {
            Thing::File(file) => self.files.get(*file),
            Thing::Page(_) => None,
        }
    }

    /// How many files are left out because they are hidden, such as the settings and the trash of Obsidian.
    #[must_use]
    pub fn hidden(&self) -> usize {
        let ignored = self.archive.ignored().iter();
        self.hidden + ignored.filter(|entry| is_hidden(&entry.name)).count()
    }

    /// How many files have names that are only likely to be theirs.
    #[must_use]
    pub fn guessed_names(&self) -> usize {
        self.archive.guessed_names()
    }

    /// The files that somebody would miss and that stay out, each with the reason.
    pub fn unusable(&self) -> impl Iterator<Item = &IgnoredEntry> {
        let ignored = self.archive.ignored().iter();
        ignored.filter(|entry| !is_hidden(&entry.name))
    }

    /// How much memory this takes, about.
    #[must_use]
    pub fn held_bytes(&self) -> usize {
        self.held_bytes + self.archive.held_bytes()
    }

    /// What a text on this page names.
    #[must_use]
    pub fn leads(&self, from: usize, address: Address<'_>) -> Option<Thing> {
        let folder = &self.leaves.get(from)?.folder;
        self.find(folder, address, self.dialect == Dialect::Obsidian)
    }
}
