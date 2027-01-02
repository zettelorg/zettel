//! Which pages there are, by the names of the files alone.
//!
//! The page `Trip 0123….md` has what is below it in the folder `Trip 0123…`, and so has the table of a database its rows. Some
//! exports leave the id out of the name of the folder.

use std::collections::{HashMap, HashSet};

use super::names::{Ending, INDEX, named, split};
use crate::tree::{MetaError, PER_NOTE};
use crate::vault::Held;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Format {
    Html,
    Markdown,
}

/// A page, as far as the names say it.
#[derive(Debug, Default)]
pub(super) struct Draft {
    pub(super) id: Option<String>,
    /// What its file is called, without the id.
    pub(super) name: String,
    /// The way to it without its ending, by which it is known if it has no id.
    pub(super) stem: String,
    /// Where its text is among the paths.
    pub(super) text: Option<(usize, Format)>,
    /// Where the tables of a database are: the one with all columns and rows comes first.
    pub(super) tables: Vec<usize>,
    pub(super) parent: Option<usize>,
    /// The least comes first among its siblings.
    pub(super) order: usize,
    /// The place of its row, if it is in a database.
    pub(super) row: Option<usize>,
}

#[derive(Debug, Default)]
pub(super) struct Plan {
    pub(super) drafts: Vec<Draft>,
    /// The other files, and the page that each belongs to, in the order of their names.
    pub(super) files: Vec<(usize, Option<usize>)>,
}

/// A folder, and what is called so in it.
type Called = (String, String);

#[derive(Default)]
struct Planning {
    plan: Plan,
    by_stem: HashMap<String, usize>,
    /// Without the ids. `None` if there are several.
    by_name: HashMap<Called, Option<usize>>,
    by_id: HashMap<Called, usize>,
    /// The page of each folder.
    owners: HashMap<String, usize>,
}

fn apart(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

fn within(folder: &str, name: &str) -> String {
    match folder {
        "" => name.to_owned(),
        folder => format!("{folder}/{name}"),
    }
}

/// The stem of a table, without what says that it has all columns and rows.
fn base_of(path: &str) -> String {
    let (folder, name) = apart(path);
    let stem = split(name).0;
    within(folder, stem.strip_suffix("_all").unwrap_or(stem))
}

impl Planning {
    /// The page with this stem, which is made if there is none.
    fn draft(&mut self, stem: String, order: usize, held: &mut Held) -> Result<usize, MetaError> {
        if let Some(known) = self.by_stem.get(&stem).copied() {
            if let Some(draft) = self.plan.drafts.get_mut(known) {
                draft.order = draft.order.min(order);
            }
            return Ok(known);
        }
        held.add(PER_NOTE + 6 * stem.len())?;
        let place = self.plan.drafts.len();
        let (folder, name) = apart(&stem);
        let (title, id) = named(name);
        let called = (folder.to_owned(), title.to_owned());
        let same = self.by_name.entry(called);
        same.and_modify(|same| *same = None).or_insert(Some(place));
        if let Some(id) = &id {
            self.by_id.insert((folder.to_owned(), id.clone()), place);
        }
        self.plan.drafts.push(Draft {
            id,
            name: title.to_owned(),
            stem: stem.clone(),
            order,
            ..Draft::default()
        });
        self.by_stem.insert(stem, place);
        Ok(place)
    }

    /// The text of a page. Not taken is the same page once more, in the other format.
    fn text(
        &mut self,
        (at, path): (usize, &str),
        format: Format,
        order: usize,
        held: &mut Held,
    ) -> Result<bool, MetaError> {
        let (folder, name) = apart(path);
        let place = self.draft(within(folder, split(name).0), order, held)?;
        let draft = self.plan.drafts.get_mut(place);
        let text = draft
            .map(|draft| &mut draft.text)
            .filter(|text| text.is_none());
        Ok(text.map(|text| *text = Some((at, format))).is_some())
    }

    /// A table of the database with this stem.
    fn table(
        &mut self,
        (at, path): (usize, &str),
        base: String,
        order: usize,
        held: &mut Held,
    ) -> Result<bool, MetaError> {
        // That with all columns and rows comes first.
        let has_all = path.len() > base.len() + ".csv".len();
        let place = self.draft(base, order, held)?;
        if let Some(draft) = self.plan.drafts.get_mut(place) {
            match has_all {
                true => draft.tables.insert(0, at),
                false => draft.tables.push(at),
            }
        }
        Ok(true)
    }

    /// The page of a folder. One without any is a page that has only what is in it.
    fn owner(&mut self, folder: &str, held: &mut Held) -> Result<Option<usize>, MetaError> {
        // Each folder once, and those above it before it.
        let mut missing = Vec::new();
        let mut at = folder;
        while !at.is_empty() && !self.owners.contains_key(at) {
            missing.push(at);
            at = apart(at).0;
        }
        for folder in missing.into_iter().rev() {
            let (above, last) = apart(folder);
            let (title, id) = named(last);
            let by_id = || self.by_id.get(&(above.to_owned(), id.clone()?)).copied();
            let by_name = || {
                let called = (above.to_owned(), title.to_owned());
                self.by_name
                    .get(&called)
                    .copied()
                    .flatten()
                    .filter(|_| id.is_none())
            };
            let known = self.by_stem.get(folder).copied();
            let owner = match known.or_else(by_id).or_else(by_name) {
                Some(owner) => owner,
                None => {
                    let owner = self.draft(folder.to_owned(), usize::MAX, held)?;
                    let parent = self.owners.get(above).copied();
                    if let Some(draft) = self.plan.drafts.get_mut(owner) {
                        draft.parent = parent;
                    }
                    owner
                }
            };
            held.add(64 + folder.len())?;
            self.owners.insert(folder.to_owned(), owner);
        }
        Ok(self.owners.get(folder).copied())
    }
}

impl Planning {
    /// A folder without a page is where the first thing in it is. `paths` are in the order of the archive.
    fn order_folders(&mut self, paths: &[(usize, String)]) {
        let mut seen: HashSet<&str> = HashSet::new();
        for (order, (_, path)) in paths.iter().enumerate() {
            let mut at = apart(path).0;
            while !at.is_empty() && seen.insert(at) {
                let owner = self.owners.get(at).copied();
                if let Some(draft) = owner.and_then(|owner| self.plan.drafts.get_mut(owner))
                    && draft.text.is_none()
                    && draft.tables.is_empty()
                {
                    draft.order = draft.order.min(order);
                }
                at = apart(at).0;
            }
        }
    }
}

impl Plan {
    /// `paths` are in the order of the archive, each with its place. That order is the one of the pages beside each other, and **says
    /// nothing else**: everything is decided in the order of the names, so that the same files are the same pages, however they were
    /// packed.
    pub(super) fn of(paths: &[(usize, String)], held: &mut Held) -> Result<Self, MetaError> {
        let mut planning = Planning::default();
        let folders: HashSet<&str> = paths.iter().map(|(_, path)| apart(path).0).collect();
        let all: HashSet<&str> = paths.iter().map(|(_, path)| path.as_str()).collect();
        let mut others = Vec::new();
        let mut by_name: Vec<(usize, &(usize, String))> = paths.iter().enumerate().collect();
        by_name.sort_by_key(|(_, (_, path))| path);
        for (order, (at, path)) in by_name {
            let is_taken = match split(apart(path).1).1 {
                _ if path == INDEX => true,
                Some(Ending::Table) => {
                    let base = base_of(path);
                    let is_database = named(apart(&base).1).1.is_some()
                        || folders.contains(&*base)
                        || (all.contains(&*format!("{base}.csv"))
                            && all.contains(&*format!("{base}_all.csv")));
                    is_database && planning.table((*at, path), base, order, held)?
                }
                Some(Ending::Html) => planning.text((*at, path), Format::Html, order, held)?,
                Some(Ending::Markdown) => {
                    planning.text((*at, path), Format::Markdown, order, held)?
                }
                None => false,
            };
            if !is_taken {
                others.push((*at, apart(path).0));
            }
        }
        for place in 0..planning.plan.drafts.len() {
            let Some(draft) = planning.plan.drafts.get(place) else {
                continue;
            };
            let folder = apart(&draft.stem).0.to_owned();
            let owner = planning.owner(&folder, held)?;
            if let Some(draft) = planning.plan.drafts.get_mut(place) {
                draft.parent = owner;
            }
        }
        for (at, folder) in others {
            let owner = planning.owner(folder, held)?;
            planning.plan.files.push((at, owner));
        }
        planning.order_folders(paths);
        Ok(planning.plan)
    }

    /// The pages in their order, parents before what is below them: the place of each among the drafts, and that of its parent in the
    /// list that is returned. The third says whether it is beside the page that it would be below.
    pub(super) fn in_order(&self) -> Vec<(usize, Option<usize>, bool)> {
        let mut below: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
        for (place, draft) in self.drafts.iter().enumerate() {
            below.entry(draft.parent).or_default().push(place);
        }
        for siblings in below.values_mut() {
            siblings.sort_by_key(|place| {
                let draft = self.drafts.get(*place);
                let row = draft.and_then(|draft| draft.row);
                // What comes off the end first is to come first.
                let order = draft.map(|draft| draft.order);
                std::cmp::Reverse((row.is_none(), row, order))
            });
        }
        let mut ordered = Vec::with_capacity(self.drafts.len());
        let tops = below.remove(&None).unwrap_or_default().into_iter();
        let mut open: Vec<(usize, Option<usize>, usize)> = tops.map(|top| (top, None, 1)).collect();
        while let Some((draft, parent, level)) = open.pop() {
            let place = ordered.len();
            ordered.push((draft, parent, level > MOST_LEVELS));
            let (parent, level) = match level < MOST_LEVELS {
                true => (Some(place), level + 1),
                false => (parent, MOST_LEVELS + 1),
            };
            let below = below.remove(&Some(draft)).unwrap_or_default();
            open.extend(below.into_iter().map(|draft| (draft, parent, level)));
        }
        ordered
    }
}

/// How deep pages come to be in each other, as for a folder of notes.
const MOST_LEVELS: usize = 1_000;

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "0123456789abcdef0123456789abcdef";
    const B: &str = "1123456789abcdef0123456789abcdef";
    const C: &str = "2123456789abcdef0123456789abcdef";

    fn tree(paths: &[String]) -> Vec<String> {
        let paths: Vec<_> = paths.iter().cloned().enumerate().collect();
        let plan = Plan::of(&paths, &mut Held::within(1 << 20)).unwrap();
        let ordered = plan.in_order();
        let level = |mut at: usize| {
            let above = std::iter::from_fn(|| {
                at = ordered[at].1?;
                Some(())
            });
            above.count()
        };
        let lines = ordered.iter().enumerate().map(|(place, (draft, ..))| {
            let files = plan
                .files
                .iter()
                .filter(|(_, owner)| *owner == Some(*draft));
            let files: Vec<&str> = files.map(|(at, _)| apart(&paths[*at].1).1).collect();
            let draft = &plan.drafts[*draft];
            let tables = draft.tables.len();
            format!(
                "{}{} {tables} {files:?}",
                "  ".repeat(level(place)),
                draft.name
            )
        });
        lines.collect()
    }

    #[test]
    fn a_page_has_what_is_in_its_folder() {
        let found = tree(&[
            "index.html".to_owned(),
            format!("Trip {A}.md"),
            format!("Tasks {B}.csv"),
            format!("Tasks {B}_all.csv"),
            format!("Trip {A}/Hotel {C}.md"),
            format!("Trip {A}/view.png"),
            format!("Trip {A}/prices.csv"),
            format!("Trip {A}/sales_all.csv"),
            format!("Tasks {B}/Pack {C}.md"),
            format!("Private/Diary {A}.md"),
            "loose.pdf".to_owned(),
        ]);
        let expected = [
            "Trip 0 [\"prices.csv\", \"sales_all.csv\", \"view.png\"]",
            "  Hotel 0 []",
            "Tasks 2 []",
            "  Pack 0 []",
            "Private 0 []",
            "  Diary 0 []",
        ];
        assert_eq!(found, expected);
    }

    #[test]
    fn a_folder_without_an_id_is_that_of_the_page_with_its_name() {
        let found = tree(&[
            format!("Trip {A}.html"),
            format!("Trip/Hotel {B}.html"),
            format!("Inn {A}.html"),
            format!("Inn {B}.html"),
            format!("Inn/Bed {C}.html"),
            "Tea.csv".to_owned(),
            "Tea/Green.md".to_owned(),
        ]);
        let expected = [
            "Trip 0 []",
            "  Hotel 0 []",
            "Inn 0 []",
            "Inn 0 []",
            "Inn 0 []",
            "  Bed 0 []",
            "Tea 1 []",
            "  Green 0 []",
        ];
        assert_eq!(found, expected);
    }

    #[test]
    fn folders_in_folders_take_no_more_than_their_share() {
        let paths = vec![(0, format!("{}b {A}.md", "a/".repeat(2_000)))];
        let plan = Plan::of(&paths, &mut Held::within(64 << 20)).unwrap();
        let ordered = plan.in_order();
        assert_eq!(ordered.len(), 2_001);
        assert_eq!(
            ordered
                .iter()
                .filter(|(.., is_too_deep)| *is_too_deep)
                .count(),
            1_001
        );
        assert!(Plan::of(&paths, &mut Held::within(1 << 20)).is_err());
    }

    /// What decides here are the names. Only which page comes before which is the order of the archive.
    #[test]
    fn a_folder_is_where_the_first_thing_in_it_is() {
        let paths = [
            "Team/Deep/last.txt".to_owned(),
            format!("Alone {A}.md"),
            format!("Team/Page {B}.md"),
        ];
        let found = tree(&paths);
        let expected = [
            "Team 0 []",
            "  Deep 0 [\"last.txt\"]",
            "  Page 0 []",
            "Alone 0 []",
        ];
        assert_eq!(found, expected);
        let [one, two, three] = paths;
        let found = tree(&[two, three, one]);
        let expected = [
            "Alone 0 []",
            "Team 0 []",
            "  Page 0 []",
            "  Deep 0 [\"last.txt\"]",
        ];
        assert_eq!(found, expected);
    }
}
