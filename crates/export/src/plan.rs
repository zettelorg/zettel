//! Where each page goes in the archive: the tree as folders.
//!
//! It is made once, before the first byte, from the tree as the reader has it, and it is all that an export
//! holds of the whole workspace: an id, a title and a few numbers for each page.

use std::collections::BTreeMap;

use zettel_api::{ExportFormat, FileName, PageId, PageTitle, Position, SpaceId, SpaceName};
use zettel_doc::markdown::RelativeAddress;

use crate::names::{Folder, Name};
use crate::paths::{self, EntryPath};
use crate::sidecar::Exported;

/// A page of the tree, as it comes from the database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leaf {
    pub id: PageId,
    /// `None` if the reader cannot open the space.
    pub space: Option<SpaceId>,
    /// The page that it is in, if the reader may see that.
    pub above: Option<PageId>,
    pub position: Option<Position>,
    pub title: PageTitle,
}

/// What an entry is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Above {
    /// The top of the archive.
    Top,
    /// A folder at the top, by its number.
    Folder(u32),
    /// Another entry.
    Page(u32),
}

#[derive(Debug)]
struct Entry {
    id: PageId,
    above: Above,
    name: Name,
    /// Its title, if that is not its name.
    title: Option<Box<str>>,
    /// How many entries are below it, at any depth. They follow it.
    below: u32,
}

/// A place in the plan. It is good for the plan that gave it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place(u32);

/// Where each page goes in the archive. It is made once, before the first byte, from the tree as the reader has
/// it, and it is all that an export holds of the whole workspace.
#[derive(Debug)]
pub struct Plan {
    format: ExportFormat,
    /// The folders at the top, each with the space that it is for, if it is for one.
    folders: Vec<(Option<SpaceId>, Name)>,
    /// Each page before the pages below it, and those in their order.
    entries: Vec<Entry>,
    by_id: Vec<(PageId, u32)>,
}

/// A page that waits for its turn while the plan is made.
struct Waiting {
    leaf: u32,
    above: Above,
    name: Name,
}

/// The tree while the plan is made.
struct Tree {
    leaves: Vec<Leaf>,
    /// For each leaf the leaves in it, in their order.
    kids: BTreeMap<u32, Vec<u32>>,
    tops: Vec<u32>,
}

impl Tree {
    fn new(mut leaves: Vec<Leaf>) -> Self {
        // A page without a position is one whose siblings the reader may not know: last, by its id.
        leaves.sort_by(|a, b| {
            let key = |leaf: &Leaf| (leaf.position.is_none(), leaf.position.clone(), leaf.id);
            key(a).cmp(&key(b))
        });
        let numbers = (0_u32..).zip(&leaves);
        let by_id: BTreeMap<PageId, u32> =
            numbers.map(|(number, leaf)| (leaf.id, number)).collect();
        let mut kids: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        let mut tops = Vec::new();
        for (number, leaf) in (0_u32..).zip(&leaves) {
            let above = leaf.above.and_then(|id| by_id.get(&id));
            match above {
                Some(above) => kids.entry(*above).or_default().push(number),
                None => tops.push(number),
            }
        }
        Self { leaves, kids, tops }
    }

    fn leaf(&self, number: u32) -> Option<&Leaf> {
        self.leaves.get(usize::try_from(number).ok()?)
    }

    fn number_of(&self, id: PageId) -> Option<u32> {
        let mut numbers = (0_u32..).zip(&self.leaves);
        numbers.find_map(|(number, leaf)| (leaf.id == id).then_some(number))
    }
}

impl Plan {
    /// The plan for what is exported. `spaces` are the ones that the reader can open, in their order.
    #[must_use]
    pub fn new(
        exported: Exported,
        format: ExportFormat,
        spaces: &[(SpaceId, SpaceName)],
        leaves: Vec<Leaf>,
    ) -> Self {
        let tree = Tree::new(leaves);
        let mut plan = Self {
            format,
            folders: Vec::new(),
            entries: Vec::new(),
            by_id: Vec::new(),
        };
        let ours = [paths::OURS, paths::INDEX, paths::LEFT_OUT].map(Name::ours);
        let mut top = Folder::with(&ours.each_ref());
        match exported {
            Exported::Workspace => plan.workspace(&tree, spaces, &mut top),
            Exported::Space { space_id } => {
                let in_space = |number: &&u32| {
                    tree.leaf(**number).and_then(|leaf| leaf.space) == Some(space_id)
                };
                let tops: Vec<u32> = tree.tops.iter().filter(in_space).copied().collect();
                plan.group(&tree, &tops, Above::Top, &mut top);
            }
            Exported::Page { page_id } => {
                let tops: Vec<u32> = tree.number_of(page_id).into_iter().collect();
                plan.group(&tree, &tops, Above::Top, &mut top);
            }
        }
        let numbers = (0_u32..).zip(&plan.entries);
        plan.by_id = numbers.map(|(number, entry)| (entry.id, number)).collect();
        plan.by_id.sort_unstable();
        plan
    }

    /// A folder for each space that has a page, and one for the pages of spaces that are not among them.
    fn workspace(&mut self, tree: &Tree, spaces: &[(SpaceId, SpaceName)], top: &mut Folder) {
        let space_of = |number: &u32| tree.leaf(*number).and_then(|leaf| leaf.space);
        let mut by_space: BTreeMap<Option<SpaceId>, Vec<u32>> = BTreeMap::new();
        for number in &tree.tops {
            let space = space_of(number).filter(|id| spaces.iter().any(|(space, _)| space == id));
            by_space.entry(space).or_default().push(*number);
        }
        let named = spaces.iter().map(|(id, name)| (Some(*id), name.as_str()));
        for (space, name) in named.chain([(None, paths::SHARED)]) {
            let Some(tops) = by_space.get(&space) else {
                continue;
            };
            let folder = u32::try_from(self.folders.len()).unwrap_or(u32::MAX);
            self.folders.push((space, top.folder(name)));
            self.group(tree, tops, Above::Folder(folder), &mut Folder::default());
        }
    }

    /// Puts `tops` and everything below them into one folder, whose names are in `names`.
    fn group(&mut self, tree: &Tree, tops: &[u32], above: Above, names: &mut Folder) {
        let mut waiting = self.named(tree, tops, above, names);
        while let Some(next) = waiting.pop() {
            let Some(leaf) = tree.leaf(next.leaf) else {
                continue;
            };
            let entry = u32::try_from(self.entries.len()).unwrap_or(u32::MAX);
            let title = leaf.title.as_str();
            self.entries.push(Entry {
                id: leaf.id,
                above: next.above,
                title: (next.name.as_str() != title).then(|| title.into()),
                name: next.name,
                below: 0,
            });
            self.count(next.above);
            let kids = tree.kids.get(&next.leaf).map_or(&[][..], Vec::as_slice);
            let below = self.named(tree, kids, Above::Page(entry), &mut Folder::default());
            waiting.extend(below);
        }
    }

    /// One more below every entry from `above` up.
    fn count(&mut self, above: Above) {
        let mut above = above;
        while let Above::Page(number) = above {
            let entry = usize::try_from(number).ok();
            let Some(entry) = entry.and_then(|it| self.entries.get_mut(it)) else {
                return;
            };
            entry.below += 1;
            above = entry.above;
        }
    }

    /// The pages of one folder with their names, the first one last, as a stack wants them.
    fn named(&self, tree: &Tree, leaves: &[u32], above: Above, names: &mut Folder) -> Vec<Waiting> {
        let named = leaves.iter().filter_map(|number| {
            let leaf = tree.leaf(*number)?;
            let name = names.page(leaf.title.as_str(), self.format.ending());
            Some(Waiting {
                leaf: *number,
                above,
                name,
            })
        });
        let mut named: Vec<Waiting> = named.collect();
        named.reverse();
        named
    }

    fn entry(&self, number: u32) -> Option<&Entry> {
        self.entries.get(usize::try_from(number).ok()?)
    }

    /// What the pages are written as.
    #[must_use]
    pub const fn format(&self) -> ExportFormat {
        self.format
    }

    /// How many pages there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The page at a place in the order of writing: each page before those below it.
    #[must_use]
    pub fn at(&self, number: usize) -> Option<(Place, PageId)> {
        let entry = self.entries.get(number)?;
        Some((Place(u32::try_from(number).ok()?), entry.id))
    }

    /// Where a page is, if it is in the export.
    #[must_use]
    pub fn place(&self, id: PageId) -> Option<Place> {
        let found = self.by_id.binary_search_by_key(&id, |(id, _)| *id).ok()?;
        self.by_id.get(found).map(|(_, number)| Place(*number))
    }

    /// The page at a place.
    #[must_use]
    pub fn id(&self, place: Place) -> Option<PageId> {
        self.entry(place.0).map(|entry| entry.id)
    }

    /// The title that the tree had.
    #[must_use]
    pub fn title(&self, place: Place) -> &str {
        let entry = self.entry(place.0);
        entry.map_or("", |entry| {
            entry.title.as_deref().unwrap_or(entry.name.as_str())
        })
    }

    /// The folders that a page is in, from the top down.
    fn above(&self, place: Place) -> Vec<&Name> {
        let mut names = Vec::new();
        let mut above = self.entry(place.0).map(|entry| entry.above);
        while let Some(Above::Page(number)) = above {
            let entry = self.entry(number);
            names.extend(entry.map(|entry| &entry.name));
            above = entry.map(|entry| entry.above);
        }
        if let Some(Above::Folder(folder)) = above {
            let folder = usize::try_from(folder)
                .ok()
                .and_then(|it| self.folders.get(it));
            names.extend(folder.map(|(_, name)| name));
        }
        names.reverse();
        names
    }

    /// The folder of what belongs to a page, from the top down.
    fn own(&self, place: Place) -> Vec<&Name> {
        let mut names = self.above(place);
        names.extend(self.entry(place.0).map(|entry| &entry.name));
        names
    }

    /// The path of the page itself, such as `General/Trip.md`. `None` for a place of another plan.
    #[must_use]
    pub fn path(&self, place: Place) -> Option<EntryPath> {
        let entry = self.entry(place.0)?;
        Some(EntryPath::new(
            self.above(place),
            &entry.name,
            self.format.ending(),
        ))
    }

    /// The pages right below a page, in their order.
    pub fn below(&self, place: Place) -> impl Iterator<Item = Place> + '_ {
        let all = self.entry(place.0).map_or(0, |entry| entry.below);
        let end = place.0.saturating_add(all);
        let mut next = place.0.saturating_add(1);
        std::iter::from_fn(move || {
            let entry = self.entry(next).filter(|_| next <= end)?;
            let place = Place(next);
            next = next.saturating_add(1).saturating_add(entry.below);
            Some(place)
        })
    }

    /// Paths for the files of a page, in its own folder, where the pages below it have their names already.
    /// They come in the order of `files`.
    #[must_use]
    pub fn files(&self, place: Place, files: &[&FileName]) -> Vec<EntryPath> {
        let mut taken = Folder::default();
        for below in self.below(place) {
            if let Some(entry) = self.entry(below.0) {
                taken.has_page(&entry.name, self.format.ending());
            }
        }
        let folder = self.own(place);
        let path = |file: &&FileName| {
            let name = taken.file(file.as_str());
            EntryPath::new(folder.iter().copied(), &name, "")
        };
        files.iter().map(path).collect()
    }

    /// The address of an entry of the archive, as a link in this page has it.
    #[must_use]
    pub fn link(&self, from: Place, to: &EntryPath) -> RelativeAddress {
        to.seen_from(self.above(from))
    }

    /// How deep a page is below the top of the archive: 0 for a page that is at the top.
    #[must_use]
    pub fn depth(&self, place: Place) -> usize {
        self.above(place).len()
    }

    /// The folder at the top that a page is in or below, if it is in one.
    #[must_use]
    pub fn top_folder(&self, place: Place) -> Option<&Name> {
        let mut above = self.entry(place.0).map(|entry| entry.above);
        while let Some(Above::Page(number)) = above {
            above = self.entry(number).map(|entry| entry.above);
        }
        let Some(Above::Folder(folder)) = above else {
            return None;
        };
        let folder = self.folders.get(usize::try_from(folder).ok()?);
        folder.map(|(_, name)| name)
    }

    /// The folder of a space, if it has one: only an export of a workspace has them, for spaces with pages.
    #[must_use]
    pub fn space_folder(&self, space: SpaceId) -> Option<&Name> {
        let found = self.folders.iter().find(|(id, _)| *id == Some(space));
        found.map(|(_, name)| name)
    }

    /// About how many bytes the plan holds.
    #[must_use]
    pub fn weight(&self) -> usize {
        let fixed = size_of::<Entry>() + size_of::<(PageId, u32)>();
        let text = |entry: &Entry| {
            entry.name.as_str().len() + entry.title.as_ref().map_or(0, |title| title.len())
        };
        self.entries.len() * fixed + self.entries.iter().map(text).sum::<usize>()
    }

    /// How many bytes the directory of the archive will have for the pages: each is there with its text and with
    /// its file for Zettel.
    #[must_use]
    pub fn directory_weight(&self) -> usize {
        let places = (0..self.entries.len()).filter_map(|number| self.at(number));
        let names = places.filter_map(|(place, id)| {
            let path = self.path(place)?;
            Some(path.as_str().len() + EntryPath::record(id).as_str().len())
        });
        names.map(|names| names + 2 * crate::zip::LISTED).sum()
    }
}

#[cfg(test)]
#[path = "plan_tests.rs"]
mod tests;
