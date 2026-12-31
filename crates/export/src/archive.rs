//! The archive of an export as it is made: pages and the bytes of files go in one after another, and the bytes
//! of the ZIP come out. It holds the plan and what is written at the end, and never more than one page.

use std::collections::BTreeMap;

use zettel_api::{
    CommentAuthor, DisplayName, FileName, Page, PageProperty, Person, Space, StoredFile, Tag,
    TagId, ThreadStatus, Timestamp, UserId,
};
use zettel_doc::blocks::links;
use zettel_doc::markdown::{Names, Places};
use zettel_doc::schema::DOC_SCHEMA_VERSION;

use crate::index::Index;
use crate::names::Ending;
use crate::page::{Below, PageDoc};
use crate::paths::EntryPath;
use crate::plan::{FilePath, Place, Plan};
use crate::sidecar::{
    Counts, DatabaseRecord, Exported, FileRecord, Format, LeftFile, LeftOut, Manifest, PageContent,
    PageRecord, SpaceRecord, ThreadRecord, Version, Why, WorkspaceRecord,
};
use crate::zip::{Pack, Stamp, ZipError, ZipWriter};
use crate::{html_page, markdown};

/// How many pages of the tree are written to `index.html` at a time.
const INDEX_STEP: usize = 500;

/// What the file of a page for Zettel ends with before its threads are in it, and what is put after them.
const THREADS_BEGIN: &[u8] = b"\"threads\":[";
const THREADS_END: &[u8] = b"]}";

/// What is the same for the whole archive.
#[derive(Debug, Clone)]
pub struct Head {
    pub exported: Exported,
    pub workspace: WorkspaceRecord,
    /// The spaces that the reader can open.
    pub spaces: Vec<Space>,
    pub exported_at: Timestamp,
    pub app_version: String,
}

/// What was read of one page.
#[derive(Debug, Clone)]
pub struct PageData {
    pub page: Page,
    /// Its tags as the reader knows them now. The manifest names each that any page has, also one that was made after the
    /// export began.
    pub tags: Vec<Tag>,
    /// Its files whose bytes are there, as the API lists them.
    pub files: Vec<StoredFile>,
    pub properties: Vec<PageProperty>,
    /// If the page is one.
    pub database: Option<DatabaseRecord>,
    /// The tags that the filters of its views name, for the manifest.
    pub filter_tags: Vec<Tag>,
    pub content: PageContent,
    /// What the pages and people are called that the content names, for this reader.
    pub names: Names,
    pub threads: Threads,
}

/// Whether threads of comments come after a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Threads {
    /// The page has none that this reader can read.
    None,
    /// [`Archive::thread`] takes each of them, and [`Archive::threads_end`] says that it was the last. The
    /// file of the page for Zettel is open until then, so a page with thousands of them is never held whole.
    Follow,
}

/// A file whose bytes the archive waits for, after its page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilePlace {
    pub file: StoredFile,
    pub path: EntryPath,
    /// Whether it has its own name there, or one that no browser runs.
    pub ending: Ending,
}

/// Why the archive cannot go on. Each is a fault of this program.
#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    #[error(transparent)]
    Zip(#[from] ZipError),
    #[error("a file for Zettel could not be written")]
    Json(#[from] serde_json::Error),
    #[error("the place is not one of this plan")]
    Place,
    #[error("the archive is closed already")]
    Closed,
    #[error("the file of a page for Zettel does not end with its threads")]
    Record,
    #[error("no page waits for its threads")]
    NoThreads,
    #[error("the threads of the page before are not ended")]
    ThreadsOpen,
}

/// Whether there is more to close.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closing {
    /// Take what there is and call again.
    More,
    /// Take what there is: it is the end of the archive.
    Done,
}

/// What is written after the last page.
#[derive(Debug)]
enum End {
    /// Nothing yet: pages and files are still written.
    Open,
    Index(Index),
    LeftOut,
    Manifest,
    Directory,
    Done,
}

/// An export while it is made: pages and the bytes of their files go in, one after another, and the bytes of
/// the ZIP come out. It holds the plan and what is written at the end, and never more than one page.
#[derive(Debug)]
pub struct Archive {
    zip: ZipWriter,
    plan: Plan,
    head: Head,
    people: BTreeMap<UserId, DisplayName>,
    tags: BTreeMap<TagId, Tag>,
    counts: Counts,
    left_out: Vec<LeftOut>,
    /// How many threads were written of the page whose file for Zettel is open for them.
    threads: Option<u64>,
    end: End,
}

impl Archive {
    #[must_use]
    pub fn new(plan: Plan, head: Head) -> Self {
        Self {
            zip: ZipWriter::new(Stamp::of(head.exported_at.into())),
            plan,
            head,
            people: BTreeMap::new(),
            tags: BTreeMap::new(),
            counts: Counts::default(),
            left_out: Vec::new(),
            threads: None,
            end: End::Open,
        }
    }

    #[must_use]
    pub const fn plan(&self) -> &Plan {
        &self.plan
    }

    /// The next bytes of the ZIP that were made and not taken, or nothing if there are none now. Call it until
    /// it gives nothing.
    pub fn take(&mut self) -> Vec<u8> {
        self.zip.take()
    }

    /// How many bytes wait to be taken.
    #[must_use]
    pub fn waiting(&self) -> usize {
        self.zip.waiting()
    }

    /// About how many bytes the archive holds between two pages: the plan, and the directory so far.
    #[must_use]
    pub fn held(&self) -> usize {
        self.plan.weight() + self.zip.held()
    }

    /// Writes a page: its text, and its file for Zettel. Its threads come next, if it says that some follow,
    /// and then the bytes of the files that it gives back, in this order.
    ///
    /// # Errors
    ///
    /// When the place is of another plan, the threads of the page before are not ended, or the archive is being
    /// closed.
    pub fn page(&mut self, place: Place, data: PageData) -> Result<Vec<FilePlace>, ArchiveError> {
        if !matches!(self.end, End::Open) {
            return Err(ArchiveError::Closed);
        }
        self.threads_are_ended()?;
        let path = self.plan.path(place).ok_or(ArchiveError::Place)?;
        let names: Vec<&FileName> = data.files.iter().map(|file| &file.name).collect();
        let paths = self.plan.files(place, &names);
        let files = data.files.iter().cloned().zip(paths);
        let files = files.map(|(file, FilePath { path, ending })| FilePlace { file, path, ending });
        let files: Vec<FilePlace> = files.collect();
        let record = record(&path, &data, &files);
        let places = self.places(place, &record, &files);
        let doc = PageDoc {
            record: &record,
            tags: data.tags.iter().collect(),
            names: &data.names,
            places: &places,
            inert: files
                .iter()
                .filter(|file| file.ending == Ending::Inert)
                .map(|file| file.file.id)
                .collect(),
            below: self.below(place),
            index: self.plan.link(place, &EntryPath::index()),
        };
        let (text, problem) = self.text(&doc);
        self.entry(&path, text.as_bytes())?;
        self.record(&record, data.threads)?;
        self.counts.pages += 1;
        self.tags.extend(
            data.tags
                .into_iter()
                .chain(data.filter_tags)
                .map(|tag| (tag.id, tag)),
        );
        self.people.extend(data.names.people);
        let edited_by = record.edited_by.as_ref().map(|by| by.person.clone());
        let by = [data.page.created_by, edited_by].into_iter().flatten();
        self.people
            .extend(by.map(|by| (by.user_id, by.display_name)));
        if let Some(why) = problem {
            self.leave_out(place, why, None);
        }
        Ok(files)
    }

    /// Nothing else is written while the file of a page for Zettel waits for its threads.
    const fn threads_are_ended(&self) -> Result<(), ArchiveError> {
        match self.threads {
            Some(_) => Err(ArchiveError::ThreadsOpen),
            None => Ok(()),
        }
    }

    /// Writes the file of a page for Zettel. One whose threads follow is left open before them.
    fn record(&mut self, record: &PageRecord, threads: Threads) -> Result<(), ArchiveError> {
        let json = serde_json::to_vec(record)?;
        let path = EntryPath::record(record.id);
        match threads {
            Threads::None => Ok(self.entry(&path, &json)?),
            Threads::Follow => {
                let head = json.strip_suffix(THREADS_END);
                let head = head.filter(|head| head.ends_with(THREADS_BEGIN));
                let head = head.ok_or(ArchiveError::Record)?;
                // Nobody knows how many bytes come: the most threads with the most comments are gigabytes.
                self.zip.start(&path, Pack::Small, u64::MAX)?;
                self.zip.write(head)?;
                self.threads = Some(0);
                Ok(())
            }
        }
    }

    /// Writes the next thread of the page that was written last, which said that its threads follow. Whoever
    /// wrote in it and whoever resolved it are among the people of the manifest.
    ///
    /// # Errors
    ///
    /// When no page waits for its threads.
    pub fn thread(&mut self, thread: &ThreadRecord) -> Result<(), ArchiveError> {
        let written = self.threads.as_mut().ok_or(ArchiveError::NoThreads)?;
        if *written > 0 {
            self.zip.write(b",")?;
        }
        *written += 1;
        self.zip.write(&serde_json::to_vec(thread)?)?;
        let resolved_by = match &thread.status {
            ThreadStatus::Open => None,
            ThreadStatus::Resolved { by, .. } => by.as_ref(),
        };
        let wrote = thread
            .comments
            .iter()
            .filter_map(|comment| match &comment.by {
                CommentAuthor::Person { person, .. } => Some(person),
                CommentAuthor::Gone => None,
            });
        let people: Vec<Person> = wrote.chain(resolved_by).cloned().collect();
        self.name(people);
        Ok(())
    }

    /// Says what the people are called whom the comments of a page mention, as this reader may know them.
    pub fn name(&mut self, people: impl IntoIterator<Item = Person>) {
        let people = people.into_iter();
        self.people
            .extend(people.map(|person| (person.user_id, person.display_name)));
    }

    /// Ends the file for Zettel of the page whose threads were written.
    ///
    /// # Errors
    ///
    /// When no page waits for its threads.
    pub fn threads_end(&mut self) -> Result<(), ArchiveError> {
        self.threads.take().ok_or(ArchiveError::NoThreads)?;
        self.zip.write(THREADS_END)?;
        Ok(self.zip.end()?)
    }

    /// The text of a page, and what is wrong with it, if anything.
    fn text(&self, doc: &PageDoc<'_>) -> (String, Option<Why>) {
        let damaged = match doc.record.content {
            PageContent::Whole { .. } => None,
            PageContent::Damaged => Some(Why::Damaged),
        };
        match self.plan.format() {
            zettel_api::ExportFormat::Html => (html_page::page(doc).into_string(), damaged),
            zettel_api::ExportFormat::Markdown => match markdown::page(doc) {
                Ok(text) => (text, damaged),
                Err(error) => {
                    let ours = EntryPath::record(doc.record.id);
                    let note = format!(
                        "This page is not here as Markdown: {error}. Its content is in `{}`.",
                        ours.as_str()
                    );
                    (markdown::page_with_note(doc, &note), Some(Why::TooLarge))
                }
            },
        }
    }

    /// Where the pages and files are that a page links to.
    fn places(&self, place: Place, record: &PageRecord, files: &[FilePlace]) -> Places {
        let mut places = Places::default();
        let PageContent::Whole { blocks } = &record.content else {
            return places;
        };
        for page in links(blocks).pages {
            let path = self.plan.place(page).and_then(|to| self.plan.path(to));
            let address = path.map(|path| self.plan.link(place, &path));
            places.pages.extend(address.map(|address| (page, address)));
        }
        let address = |file: &FilePlace| (file.file.id, self.plan.link(place, &file.path));
        places.files = files.iter().map(address).collect();
        places
    }

    fn below(&self, place: Place) -> Vec<Below> {
        let below = self.plan.below(place).filter_map(|below| {
            let path = self.plan.path(below)?;
            Some(Below {
                title: self.plan.title(below).to_owned(),
                address: self.plan.link(place, &path),
            })
        });
        below.collect()
    }

    /// A whole entry of text.
    fn entry(&mut self, path: &EntryPath, bytes: &[u8]) -> Result<(), ZipError> {
        self.zip.start(path, Pack::Small, bytes.len() as u64)?;
        self.zip.write(bytes)?;
        self.zip.end()
    }

    fn leave_out(&mut self, place: Place, why: Why, file: Option<LeftFile>) {
        let Some((path, page_id)) = self.plan.path(place).zip(self.plan.id(place)) else {
            return;
        };
        self.left_out.push(LeftOut {
            why,
            page_id,
            title: self.plan.title(place).to_owned(),
            path: path.as_str().to_owned(),
            file,
        });
    }

    /// Says that a page of the plan is not there any more, or not for this reader.
    pub fn gone(&mut self, place: Place) {
        self.leave_out(place, Why::Gone, None);
    }

    /// Says that the bytes of a file were not there when its turn came.
    pub fn file_lost(&mut self, place: Place, file: &FilePlace) {
        let left = LeftFile {
            id: file.file.id,
            name: file.file.name.clone(),
        };
        self.leave_out(place, Why::FileLost, Some(left));
    }

    /// Begins the bytes of a file.
    ///
    /// # Errors
    ///
    /// When another entry is open.
    pub fn file_start(&mut self, file: &FilePlace) -> Result<(), ArchiveError> {
        self.threads_are_ended()?;
        Ok(self
            .zip
            .start(&file.path, Pack::AsItIs, u64::from(file.file.size_bytes))?)
    }

    /// The next bytes of the file.
    ///
    /// # Errors
    ///
    /// When no file was begun.
    pub fn file_piece(&mut self, bytes: &[u8]) -> Result<(), ArchiveError> {
        self.counts.file_bytes += bytes.len() as u64;
        Ok(self.zip.write(bytes)?)
    }

    /// Ends the file.
    ///
    /// # Errors
    ///
    /// When no file was begun.
    pub fn file_end(&mut self) -> Result<(), ArchiveError> {
        self.counts.files += 1;
        Ok(self.zip.end()?)
    }

    /// Writes the next part of the end of the archive: the tree, the list of what is missing, the manifest, the
    /// directory. Each call makes a bounded number of bytes.
    ///
    /// # Errors
    ///
    /// When a file is still open.
    pub fn close(&mut self) -> Result<Closing, ArchiveError> {
        self.threads_are_ended()?;
        let next = match &mut self.end {
            End::Open => self.begin_index()?,
            End::Index(index) => match index.step(&self.plan, INDEX_STEP) {
                Some(html) => {
                    self.zip.write(html.as_str().as_bytes())?;
                    return Ok(Closing::More);
                }
                None => {
                    let end = index.end();
                    self.zip.write(end.as_str().as_bytes())?;
                    self.zip.end()?;
                    End::LeftOut
                }
            },
            End::LeftOut => {
                if !self.left_out.is_empty() {
                    let text = left_out_text(&self.left_out);
                    self.entry(&EntryPath::left_out(), text.as_bytes())?;
                }
                End::Manifest
            }
            End::Manifest => {
                let manifest = serde_json::to_vec_pretty(&self.manifest())?;
                self.entry(&EntryPath::manifest(), &manifest)?;
                End::Directory
            }
            End::Directory => {
                self.zip.finish()?;
                End::Done
            }
            End::Done => return Ok(Closing::Done),
        };
        self.end = next;
        Ok(Closing::More)
    }

    fn begin_index(&mut self) -> Result<End, ZipError> {
        match self.plan.format() {
            zettel_api::ExportFormat::Markdown => Ok(End::LeftOut),
            zettel_api::ExportFormat::Html => {
                self.zip.start(&EntryPath::index(), Pack::Small, 0)?;
                let head = Index::begin(self.head.workspace.name.as_str());
                self.zip.write(head.as_str().as_bytes())?;
                Ok(End::Index(Index::default()))
            }
        }
    }

    fn manifest(&self) -> Manifest {
        let space = |space: &Space| SpaceRecord {
            id: space.id,
            kind: space.kind,
            name: space.name.clone(),
            icon: space.icon.clone(),
            position: space.sort_key.clone(),
            folder: self
                .plan
                .space_folder(space.id)
                .map(|name| name.as_str().to_owned()),
        };
        let person = |(user_id, name): (&UserId, &DisplayName)| zettel_api::Person {
            user_id: *user_id,
            display_name: name.clone(),
        };
        let mut tags: Vec<Tag> = self.tags.values().cloned().collect();
        tags.sort_by_cached_key(|tag| (tag.name.as_str().to_lowercase(), tag.id));
        Manifest {
            format: Format::ZettelExport,
            version: Version::One,
            doc_schema_version: DOC_SCHEMA_VERSION,
            app_version: self.head.app_version.clone(),
            exported_at: self.head.exported_at,
            content: self.plan.format(),
            exported: self.head.exported,
            workspace: self.head.workspace.clone(),
            spaces: self.head.spaces.iter().map(space).collect(),
            tags,
            people: self.people.iter().map(person).collect(),
            counts: self.counts,
            left_out: self.left_out.clone(),
        }
    }
}

/// What the file for Zettel says about a page.
fn record(path: &EntryPath, data: &PageData, files: &[FilePlace]) -> PageRecord {
    let page = &data.page;
    let file = |file: &FilePlace| FileRecord {
        file: file.file.clone(),
        path: file.path.as_str().to_owned(),
    };
    PageRecord {
        id: page.id,
        path: path.as_str().to_owned(),
        space_id: page.in_space_id,
        parent_id: page.parent_page_id,
        placement: page.placement(),
        position: page.sort_key.clone(),
        title: page.title.clone(),
        other_names: page.other_names.clone(),
        icon: page.icon.clone(),
        tags: data.tags.iter().map(|tag| tag.id).collect(),
        created_at: page.created_at,
        created_by: page.created_by.as_ref().map(|by| by.user_id),
        updated_at: page.updated_at,
        edited_by: page.edited_by.clone(),
        files: files.iter().map(file).collect(),
        properties: data.properties.clone(),
        database: data.database.clone(),
        content: data.content.clone(),
        // They are written after it, one at a time.
        threads: Vec::new(),
    }
}

/// `Left out.txt`
fn left_out_text(left_out: &[LeftOut]) -> String {
    let mut text = String::from("These were to be in this export and are not.\n\n");
    for left in left_out {
        let title = if left.title.is_empty() {
            crate::names::UNTITLED
        } else {
            &left.title
        };
        let file = left.file.as_ref().map(|file| file.name.as_str());
        let why = match left.why {
            Why::Gone => "the page was deleted or closed to you while the export ran".to_owned(),
            Why::Damaged => "its content could not be read".to_owned(),
            Why::TooLarge => {
                "too large for Markdown; its content is in the folder zettel".to_owned()
            }
            Why::FileLost => format!("the file {} is missing", file.unwrap_or_default()),
        };
        text.push_str(&format!("{} ({title}): {why}\n", left.path));
    }
    text
}
