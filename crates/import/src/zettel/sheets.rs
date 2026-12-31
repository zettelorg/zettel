//! The pages of an export, in the tree that they were in.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use zettel_api::{
    Icon, OtherName, PageId, PageTitle, Placement, Position, PropertyHome, PropertyId, SpaceId,
    TagId, Timestamp,
};
use zettel_export::{EntryPath as ExportPath, Exported, PageHead, SpaceRecord, Why};

use super::names::{Belongs, Names};
use super::{Archive, EntryPath, Lack, Manifest, MetaError, Missing, PageFile};
use crate::foreign::Foreign;

/// Which page of an export something is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetId {
    /// A page, by its id where it comes from.
    Page(Foreign<PageId>),
    /// A space, whose pages are below it.
    Space(Foreign<SpaceId>),
}

/// Why a page is not below the one that it was below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moved {
    /// The export does not have that one.
    ParentMissing,
    /// Whoever made the export could not open that one.
    ParentHidden,
    /// It would be deeper than pages can be.
    TooDeep,
}

/// A page of an export, without what is on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    /// Where it comes from.
    pub id: SheetId,
    /// What it is called.
    pub title: PageTitle,
    /// Its icon.
    pub icon: Option<Icon>,
    /// What else it is called.
    pub other_names: Vec<OtherName>,
    /// When it was made and edited last, as the file says it. `None` for a space.
    pub times: Option<(Timestamp, Timestamp)>,
    /// The page above it, by its place among the sheets. `None` at the top of the export.
    pub parent: Option<usize>,
    /// Why it is there, if it was somewhere else.
    pub moved: Option<Moved>,
    /// How many of its files the archive does not have.
    pub lost_files: usize,
    /// Its Markdown or HTML, if the archive has that.
    pub text: Option<EntryPath>,
    /// Its file for Zettel. `None` for a space.
    pub record: Option<EntryPath>,
    /// Whether the pages below it are its rows.
    pub is_database: bool,
    pub(super) tags: Vec<TagId>,
    pub(super) files: Range<usize>,
}

/// What is known of a page before its place is.
#[derive(Debug)]
pub(super) struct Loose {
    sheet: Sheet,
    page: PageId,
    space: Option<SpaceId>,
    above: Option<PageId>,
    /// Whether it is below a page that nobody could tell of.
    is_detached: bool,
    position: Option<Position>,
}

/// What the heads of all pages say, while they are read one after the other.
#[derive(Debug)]
pub(super) struct Gathered {
    pub(super) pages: Vec<Loose>,
    pub(super) missing: Vec<Missing>,
    pub(super) files: Vec<PageFile>,
    pub(super) by_property: HashMap<Foreign<PropertyId>, Foreign<PageId>>,
    pub(super) names: Names,
    pub(super) held_bytes: usize,
    most_held: usize,
    lost_files: HashMap<PageId, usize>,
}

/// How deep pages come to be in each other. Zettel has no limit of its own, and nobody has as many levels: this is for
/// whoever writes a file by hand, because each page is asked for all that are above it.
const MAX_LEVELS: usize = 1_000;

/// What a page or a file takes in the tables that find it by its id.
pub(super) const FOR_A_TABLE: usize = 128;

impl Gathered {
    pub(super) fn within(
        most_held: usize,
        (manifest, held): (&Manifest, usize),
    ) -> Result<Self, MetaError> {
        let mut gathered = Self {
            pages: Vec::new(),
            missing: Vec::new(),
            files: Vec::new(),
            by_property: HashMap::new(),
            names: Names::default(),
            held_bytes: 0,
            most_held,
            lost_files: HashMap::new(),
        };
        gathered.hold(held)?;
        for left in &manifest.left_out {
            match left.why {
                Why::Gone => gathered.lacks(left.page_id.0.to_string(), &left.title, Lack::Gone)?,
                Why::FileLost => {
                    gathered.hold(FOR_A_TABLE)?;
                    *gathered.lost_files.entry(left.page_id).or_default() += 1;
                }
                // The file of the page for Zettel says the one, and has all that the other is about.
                Why::Damaged | Why::TooLarge => {}
            }
        }
        Ok(gathered)
    }

    /// How much memory there is for the rest.
    pub(super) fn left(&self) -> usize {
        self.most_held.saturating_sub(self.held_bytes)
    }

    fn hold(&mut self, bytes: usize) -> Result<(), MetaError> {
        self.held_bytes = self.held_bytes.saturating_add(bytes);
        match self.held_bytes > self.most_held {
            true => Err(MetaError::TooManyDetails),
            false => Ok(()),
        }
    }

    fn lacks(&mut self, id: String, title: &str, lack: Lack) -> Result<(), MetaError> {
        let title = PageTitle::nearest(title).as_str().to_owned();
        self.hold(size_of::<Missing>() + id.len() + title.len())?;
        self.missing.push(Missing { id, title, lack });
        Ok(())
    }

    /// A page whose file says nothing. It is called by its id at least.
    pub(super) fn missing(&mut self, record: &EntryPath, lack: Lack) -> Result<(), MetaError> {
        self.lacks(id_in(record).to_owned(), "", lack)
    }

    pub(super) fn page<R>(
        &mut self,
        record: EntryPath,
        head: PageHead,
        archive: &Archive<R>,
    ) -> Result<(), MetaError> {
        // Each file is the only one at its path, so no two pages have one id.
        let (folder, ending) = (ExportPath::PAGES, ExportPath::RECORD_ENDING);
        if format!("{folder}{}{ending}", head.id.0) != record.as_str() {
            return self.missing(&record, Lack::Damaged);
        }
        let first = self.files.len();
        let mut absent = 0;
        for file in head.files {
            let Ok(entry) = EntryPath::parse(&file.path) else {
                absent += 1;
                continue;
            };
            absent += usize::from(!archive.has_name(&entry));
            let known = archive.known(&entry);
            let text = known.as_ref().map_or(entry.as_str().len(), |_known| 0);
            self.hold(size_of::<PageFile>() + FOR_A_TABLE + text + file.file.name.as_str().len())?;
            self.files.push(PageFile {
                id: Foreign::new(file.file.id),
                name: file.file.name,
                is_image: file.file.kind == zettel_api::FileKind::Image,
                entry: known.unwrap_or(entry),
            });
        }
        let names = head.other_names.iter().map(|name| name.as_str().len());
        let names = names.sum::<usize>() + head.other_names.len() * size_of::<OtherName>();
        let tags = head.tags.len() * size_of::<TagId>();
        self.hold(size_of::<Loose>() + FOR_A_TABLE + head.title.as_str().len() + names + tags)?;
        let text = EntryPath::parse(&head.path).ok();
        for column in head.database.iter().flatten() {
            if column.home == Some(PropertyHome::Database) {
                self.hold(FOR_A_TABLE)?;
                // One that two databases claim to have is that of the first.
                let home = self.by_property.entry(Foreign::new(column.id));
                home.or_insert(Foreign::new(head.id));
            } else {
                // A database shows its own and those of the workspace, and no other.
                let held = self.names.add(column, Belongs::ToTheWorkspace);
                self.hold(held)?;
            }
        }
        for property in &head.properties {
            let belongs = match property.home {
                Some(PropertyHome::Workspace) => Belongs::ToTheWorkspace,
                Some(PropertyHome::Database | PropertyHome::NotTold) | None => Belongs::Elsewhere,
            };
            let held = self.names.add(property, belongs);
            self.hold(held)?;
        }
        self.pages.push(Loose {
            sheet: Sheet {
                id: SheetId::Page(Foreign::new(head.id)),
                title: head.title,
                icon: head.icon,
                other_names: head.other_names,
                times: Some((head.created_at, head.updated_at)),
                parent: None,
                moved: None,
                // The export knows of those that went away while it was made. They are not in the archive either.
                lost_files: (self.lost_files.get(&head.id).copied())
                    .map_or(absent, |lost| lost.max(absent)),
                text: text.and_then(|text| archive.known(&text)),
                record: Some(record),
                is_database: head.database.is_some(),
                tags: head.tags,
                files: first..self.files.len(),
            },
            page: head.id,
            space: head.space_id,
            above: head.parent_id.filter(|above| *above != head.id),
            is_detached: head.placement == Placement::Detached,
            position: head.position,
        });
        Ok(())
    }
}

/// What the file of a page is called, which is the id of the page.
fn id_in(record: &EntryPath) -> &str {
    let name = record.file_name();
    name.strip_suffix(ExportPath::RECORD_ENDING).unwrap_or(name)
}

/// Puts the pages into their tree.
pub(super) fn sheets(mut pages: Vec<Loose>, manifest: &Manifest) -> Vec<Sheet> {
    // A page without a position is one whose siblings the reader could not know: last, by its id, as in the archive.
    pages.sort_by(|a, b| {
        let key = |page: &Loose| (page.position.is_none(), page.position.clone(), page.page);
        key(a).cmp(&key(b))
    });
    let mut tree = Tree::of(pages, manifest);
    if manifest.exported == Exported::Workspace {
        let mut spaces: Vec<&SpaceRecord> = manifest.spaces.iter().collect();
        spaces.sort_by(|a, b| (&a.position, a.id).cmp(&(&b.position, b.id)));
        let mut own = tree.in_spaces(&manifest.spaces);
        for space in spaces {
            // One that the file has twice is there once.
            tree.space(space, own.remove(&space.id).unwrap_or_default());
        }
    }
    let tops = std::mem::take(&mut tree.tops);
    tree.grow(tops, None);
    tree.leave_none();
    tree.sheets
}

/// A page and where it goes.
struct Spot {
    page: usize,
    parent: Option<usize>,
    level: usize,
}

#[derive(Default)]
struct Tree {
    /// `None` once it has its place.
    loose: Vec<Option<Loose>>,
    below: Vec<Vec<usize>>,
    /// The page that each is in, if the export has it.
    above: Vec<Option<usize>>,
    /// Those that are in no other page, in their order.
    tops: Vec<usize>,
    sheets: Vec<Sheet>,
}

impl Tree {
    fn of(pages: Vec<Loose>, manifest: &Manifest) -> Self {
        let by_id = pages.iter().enumerate();
        let by_id: HashMap<PageId, usize> = by_id.map(|(at, page)| (page.page, at)).collect();
        let mut tree = Self {
            below: vec![Vec::new(); pages.len()],
            ..Self::default()
        };
        for (at, mut page) in pages.into_iter().enumerate() {
            let above = page.above.map(|above| by_id.get(&above));
            tree.above.push(above.flatten().copied());
            if let Some(Some(above)) = above {
                if let Some(below) = tree.below.get_mut(*above) {
                    below.push(at);
                }
            } else {
                // The page that was exported was somewhere, and nobody has asked for what is above it.
                let is_whole = manifest.exported == Exported::Page { page_id: page.page };
                page.sheet.moved = match above {
                    _ if is_whole => None,
                    Some(_) => Some(Moved::ParentMissing),
                    None if page.is_detached => Some(Moved::ParentHidden),
                    None => None,
                };
                tree.tops.push(at);
            }
            tree.loose.push(Some(page));
        }
        tree
    }

    /// Takes the pages at the top out that are in a space of the export, for each of these.
    fn in_spaces(&mut self, spaces: &[SpaceRecord]) -> HashMap<SpaceId, Vec<usize>> {
        let mut own: HashMap<SpaceId, Vec<usize>> =
            spaces.iter().map(|space| (space.id, Vec::new())).collect();
        for at in std::mem::take(&mut self.tops) {
            let page = self.loose.get(at).and_then(Option::as_ref);
            let space = page.and_then(|page| page.space);
            match space.and_then(|space| own.get_mut(&space)) {
                Some(own) => own.push(at),
                None => self.tops.push(at),
            }
        }
        own
    }

    /// A space is a page with its pages below it. One without any is left out: there is nothing in it.
    fn space(&mut self, space: &SpaceRecord, own: Vec<usize>) {
        if own.is_empty() {
            return;
        }
        let place = self.sheets.len();
        self.sheets.push(Sheet {
            id: SheetId::Space(Foreign::new(space.id)),
            title: PageTitle::nearest(space.name.as_str()),
            icon: space.icon.clone(),
            other_names: Vec::new(),
            times: None,
            parent: None,
            moved: None,
            lost_files: 0,
            text: None,
            record: None,
            is_database: false,
            tags: Vec::new(),
            files: 0..0,
        });
        self.grow(own, Some(place));
    }

    /// Gives these pages their places below `parent`, each before the pages below it.
    fn grow(&mut self, pages: Vec<usize>, parent: Option<usize>) {
        let level = 1 + usize::from(parent.is_some());
        let spot = |page| Spot {
            page,
            parent,
            level,
        };
        let mut open: Vec<Spot> = pages.into_iter().rev().map(spot).collect();
        while let Some(Spot {
            page,
            parent,
            level,
        }) = open.pop()
        {
            // Somebody can have written that a page is below itself.
            let Some(loose) = self.loose.get_mut(page).and_then(Option::take) else {
                continue;
            };
            let place = self.sheets.len();
            let is_too_deep = level > MAX_LEVELS;
            let mut sheet = loose.sheet;
            sheet.parent = parent;
            sheet.moved = is_too_deep.then_some(Moved::TooDeep).or(sheet.moved);
            self.sheets.push(sheet);
            let (parent, level) = match level < MAX_LEVELS {
                true => (Some(place), level + 1),
                // Beside this one.
                false => (parent, MAX_LEVELS + 1),
            };
            let below = self.below.get_mut(page).map(std::mem::take);
            let below = below.unwrap_or_default().into_iter().rev();
            open.extend(below.map(|page| Spot {
                page,
                parent,
                level,
            }));
        }
    }

    /// What is left are pages that are below each other in a circle, and what is below those. One of each circle goes to the top.
    fn leave_none(&mut self) {
        for at in 0..self.loose.len() {
            if self.loose.get(at).is_none_or(Option::is_none) {
                continue;
            }
            let first = self.in_circle(at);
            if let Some(page) = self.loose.get_mut(first).and_then(Option::as_mut) {
                page.sheet.moved = Some(Moved::ParentMissing);
            }
            // With everything below the circle, so also with the one that led there.
            self.grow(vec![first], None);
        }
    }

    /// The first page of the circle that is above this one, or that it is in.
    fn in_circle(&self, at: usize) -> usize {
        let above = |page: &usize| self.above.get(*page).copied().flatten();
        let mut seen = HashSet::new();
        let mut way = std::iter::successors(Some(at), above);
        way.find(|page| !seen.insert(*page)).unwrap_or(at)
    }
}
