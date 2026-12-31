//! The pages of a vault, by the paths of its files.

use std::collections::HashMap;
use std::sync::Arc;

use sha2::{Digest as _, Sha256};
use zettel_api::{OtherName, PageTitle, Timestamp};

use super::names::folded;
use super::{Held, Thing};
use crate::archive::EntryPath;
use crate::tree::MetaError;

/// How deep pages come to be in each other, as for an export of Zettel.
const MAX_LEVELS: usize = 1_000;

/// How long an id is, in characters: as long as the database keeps one.
const LONGEST_ID: usize = 100;

/// What a page takes beside its texts.
const PER_LEAF: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Markdown.
    Note,
    /// A drawing of Obsidian.
    Canvas,
    /// A folder without a note of its own.
    Folder,
    /// Not in the vault: the files that no note shows and that are in no folder with a page.
    Files,
}

/// A page of a vault, without what is on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leaf {
    /// Its path, by which another import of the same vault finds it. It begins with a `/`, as no id of another program does. A
    /// long one is shortened, and stays another one than any other.
    pub id: String,
    pub kind: Kind,
    pub title: PageTitle,
    pub other_names: Vec<OtherName>,
    /// Its tags as they are written. Some may be none here.
    pub tags: Vec<String>,
    /// When it was made and edited last, as far as anything says it.
    pub times: Option<(Timestamp, Timestamp)>,
    /// The page above it, by its place. `None` at the top.
    pub parent: Option<usize>,
    /// It is beside the page that it would be below.
    pub is_too_deep: bool,
    /// Its text, if it should have one.
    pub note: Option<EntryPath>,
    /// Another number for another text.
    pub sum: Option<i64>,
    /// The files in it that belong to no other page, by their places.
    pub files: Vec<usize>,
    /// The folder that its links go out from.
    pub(super) folder: Arc<str>,
}

/// A page before anything of it was read.
#[derive(Debug, Clone)]
pub(super) struct Planned {
    pub(super) id: String,
    pub(super) kind: Kind,
    /// Of its file or its folder.
    pub(super) name: String,
    /// Where its text is among the paths.
    pub(super) note: Option<usize>,
    pub(super) folder: Arc<str>,
    pub(super) parent: Option<usize>,
    pub(super) is_too_deep: bool,
}

/// Which page each file becomes or belongs to.
#[derive(Debug, Default)]
pub(super) struct Plan {
    pub(super) leaves: Vec<Planned>,
    /// For each path.
    pub(super) things: Vec<Thing>,
    /// The files that are no notes, by their paths, and the page of the nearest folder that has one.
    pub(super) files: Vec<(usize, Option<usize>)>,
    /// The page of each folder, by its folded path.
    pub(super) folders: HashMap<String, usize>,
}

/// What a file becomes, by the end of its name. `None`: it is a file and stays one.
pub(super) fn kind_of(path: &str) -> Option<Kind> {
    let (_, ending) = path.rsplit_once('.')?;
    let is = |known: &str| ending.eq_ignore_ascii_case(known);
    if is("md") || is("markdown") {
        Some(Kind::Note)
    } else if is("canvas") {
        Some(Kind::Canvas)
    } else {
        None
    }
}

/// What a page of this path is known by.
pub(super) fn id(path: &str) -> String {
    let whole = format!("/{path}");
    if whole.chars().count() <= LONGEST_ID {
        return whole;
    }
    let digest = Sha256::digest(path);
    let digest: String = digest
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let begin = LONGEST_ID - digest.len() - 1;
    format!("{}…{digest}", whole.chars().take(begin).collect::<String>())
}

/// The name without what comes after its last dot.
fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

fn parent_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

fn name_of(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

/// A name so that `2` comes before `10`, and `b` after `A`.
fn sortable(name: &str) -> String {
    let mut sortable = String::with_capacity(name.len() + 8);
    let name = folded(name);
    let mut rest = name.as_str();
    while let Some(at) = rest.find(|c: char| c.is_ascii_digit()) {
        let (before, from) = rest.split_at(at);
        let end = from
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(from.len());
        let (digits, after) = from.split_at(end);
        let digits = digits.trim_start_matches('0');
        let length = u8::try_from(digits.len()).unwrap_or(u8::MAX);
        sortable.push_str(before);
        // Between the signs before digits and the letters after them.
        sortable.push('0');
        sortable.push(char::from(length));
        sortable.push_str(digits);
        rest = after;
    }
    sortable.push_str(rest);
    sortable
}

/// A folder or a note while the tree is made.
#[derive(Debug)]
struct Node {
    /// `None` for a note.
    folder: Option<Arc<str>>,
    note: Option<usize>,
    /// The path that it is known by. That of a folder ends with a `/`, unless the note beside it is its text.
    path: String,
    below: Vec<usize>,
}

#[derive(Default)]
struct Nodes {
    all: Vec<Node>,
    /// Those of the folders, by their paths.
    folders: HashMap<Arc<str>, usize>,
    tops: Vec<usize>,
}

impl Nodes {
    fn put(&mut self, node: Node, above: &str) -> usize {
        let place = self.all.len();
        self.all.push(node);
        let above = self.folders.get(above).copied();
        match above.and_then(|above| self.all.get_mut(above)) {
            Some(above) => above.below.push(place),
            None => self.tops.push(place),
        }
        place
    }

    /// A folder, with all that it is in.
    fn folder(&mut self, path: &str, held: &mut Held) -> Result<(), MetaError> {
        let mut missing = Vec::new();
        let mut at = path;
        while !at.is_empty() && !self.folders.contains_key(at) {
            missing.push(at);
            at = parent_of(at);
        }
        for path in missing.into_iter().rev() {
            held.add(PER_LEAF + 4 * path.len())?;
            let folder: Arc<str> = path.into();
            let node = Node {
                folder: Some(folder.clone()),
                note: None,
                // A ZIP can have a file that is called like it.
                path: format!("{path}/"),
                below: Vec::new(),
            };
            let place = self.put(node, parent_of(path));
            self.folders.insert(folder, place);
        }
        Ok(())
    }
}

/// How well a note fits as the text of the folder that it is in: the least is the best.
fn rank(note: &str, folder: &str) -> Option<usize> {
    let name = folded(stem(name_of(note)));
    let own = folded(name_of(folder));
    ["index", "readme", &own]
        .iter()
        .position(|it| name == **it && !name.is_empty())
}

impl Plan {
    pub(super) fn of(paths: &[String], held: &mut Held) -> Result<Self, MetaError> {
        let mut nodes = Nodes::default();
        let is_note = |path: &str| kind_of(path) == Some(Kind::Note);
        for path in paths.iter().filter(|path| kind_of(path).is_some()) {
            nodes.folder(parent_of(path), held)?;
        }
        // The text of each folder.
        let mut texts: HashMap<&str, (usize, usize)> = HashMap::new();
        for (at, path) in paths.iter().enumerate().filter(|(_, path)| is_note(path)) {
            let beside = path.get(..stem(path).len()).unwrap_or_default();
            let inside = parent_of(path);
            let of_beside = nodes.folders.contains_key(beside).then_some((beside, 0));
            let of_inside = || {
                Some((
                    inside,
                    1 + rank(path, inside).filter(|_| !inside.is_empty())?,
                ))
            };
            if let Some((folder, rank)) = of_beside.or_else(of_inside) {
                let best = texts.entry(folder).or_insert((rank, at));
                *best = (*best).min((rank, at));
            }
        }
        for (folder, (rank, note)) in &texts {
            let node = nodes
                .folders
                .get(*folder)
                .and_then(|at| nodes.all.get_mut(*at));
            if let Some(node) = node {
                node.note = Some(*note);
                // One inside of it can come and go, and the folder is the same.
                if *rank == 0 {
                    node.path = paths.get(*note).cloned().unwrap_or_default();
                }
            }
        }
        let is_text: std::collections::HashSet<usize> = texts.values().map(|(_, at)| *at).collect();
        for (at, path) in paths.iter().enumerate() {
            if kind_of(path).is_some() && !is_text.contains(&at) {
                held.add(PER_LEAF + 2 * path.len())?;
                let node = Node {
                    folder: None,
                    note: Some(at),
                    path: path.clone(),
                    below: Vec::new(),
                };
                nodes.put(node, parent_of(path));
            }
        }
        let mut plan = Self {
            things: vec![Thing::File(0); paths.len()],
            ..Self::default()
        };
        plan.grow(nodes, paths);
        plan.keep_files(paths);
        Ok(plan)
    }

    /// Gives each page its place, before those below it.
    fn grow(&mut self, mut nodes: Nodes, paths: &[String]) {
        let order = |nodes: &[Node], at: &usize| {
            let node = nodes.get(*at);
            let path = node.map_or("", |node| node.folder.as_deref().unwrap_or(&node.path));
            // What is about all of it comes first, and a folder before the notes beside it.
            let is_first = !path.contains('/') && rank(path, "").is_some();
            let is_note = node.is_none_or(|node| node.folder.is_none());
            (!is_first, is_note, sortable(name_of(path)))
        };
        let sorted = |nodes: &[Node], mut some: Vec<usize>| {
            some.sort_by_cached_key(|at| order(nodes, at));
            some.reverse();
            some
        };
        let tops = std::mem::take(&mut nodes.tops);
        let mut open: Vec<(usize, Option<usize>, usize)> = sorted(&nodes.all, tops)
            .into_iter()
            .map(|at| (at, None, 1))
            .collect();
        while let Some((at, parent, level)) = open.pop() {
            let Some(node) = nodes.all.get_mut(at) else {
                continue;
            };
            let place = self.leaves.len();
            let below = std::mem::take(&mut node.below);
            let kind = node.note.and_then(|note| kind_of(paths.get(note)?));
            let name = match &node.folder {
                Some(folder) => name_of(folder),
                None => stem(name_of(&node.path)),
            };
            if let Some(thing) = node.note.and_then(|note| self.things.get_mut(note)) {
                *thing = Thing::Page(place);
            }
            if let Some(folder) = &node.folder {
                self.folders.entry(folded(folder)).or_insert(place);
            }
            self.leaves.push(Planned {
                id: id(&node.path),
                kind: kind.unwrap_or(Kind::Folder),
                name: name.to_owned(),
                note: node.note,
                folder: parent_of(&node.path).into(),
                parent,
                is_too_deep: level > MAX_LEVELS,
            });
            let (parent, level) = match level < MAX_LEVELS {
                true => (Some(place), level + 1),
                false => (parent, MAX_LEVELS + 1),
            };
            let below = sorted(&nodes.all, below).into_iter();
            open.extend(below.map(|at| (at, parent, level)));
        }
    }

    fn keep_files(&mut self, paths: &[String]) {
        let files = paths.iter().enumerate();
        for (at, path) in files.filter(|(_, path)| kind_of(path).is_none()) {
            if let Some(thing) = self.things.get_mut(at) {
                *thing = Thing::File(self.files.len());
            }
            self.files.push((at, self.nearest(parent_of(path))));
        }
    }

    /// The page of the nearest folder that has one. A folder with a page is in one with a page, so half of those that are
    /// left are out of the question each time: a path can go through two thousand, and an archive have as many such paths
    /// as it likes.
    fn nearest(&self, folder: &str) -> Option<usize> {
        let folder = folded(folder);
        let mut ends: Vec<usize> = folder.match_indices('/').map(|(at, _)| at).collect();
        ends.push(folder.len());
        let page = |end: usize| self.folders.get(folder.get(..end)?).copied();
        let with_page = ends.partition_point(|end| page(*end).is_some());
        page(*ends.get(with_page.checked_sub(1)?)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tree of these files, a line for each page.
    fn tree(paths: &[&str]) -> Vec<String> {
        let mut paths: Vec<String> = paths.iter().map(|path| (*path).to_owned()).collect();
        paths.sort();
        let mut held = Held {
            bytes: 0,
            most: 1 << 20,
        };
        let plan = Plan::of(&paths, &mut held).unwrap();
        let level = |mut at: usize| {
            let above = std::iter::from_fn(|| {
                at = plan.leaves[at].parent?;
                Some(())
            });
            above.count()
        };
        let line = |(at, leaf): (usize, &Planned)| {
            let files = plan.files.iter().filter(|(_, owner)| *owner == Some(at));
            let files: Vec<&str> = files.map(|(file, _)| name_of(&paths[*file])).collect();
            format!(
                "{}{} {} {files:?}",
                "  ".repeat(level(at)),
                leaf.name,
                leaf.id
            )
        };
        plan.leaves.iter().enumerate().map(line).collect()
    }

    #[test]
    fn a_folder_is_a_page_with_its_note() {
        let found = tree(&[
            "b.md",
            "A.md",
            "note 10.md",
            "note 2.md",
            "loose.pdf",
            "empty/only.png",
            "Trip/day.md",
            "Trip.md",
            "Trip/index.md",
            "Trip/pictures/a.png",
            "index.md",
            "docs/README.md",
            "docs/guide/Guide.MD",
            "docs/guide/x.md",
            "deep/down/here.md",
            "Board.canvas",
        ]);
        assert_eq!(
            found,
            [
                "index /index.md []",
                "deep /deep/ []",
                "  down /deep/down/ []",
                "    here /deep/down/here.md []",
                "docs /docs/ []",
                "  guide /docs/guide/ []",
                "    x /docs/guide/x.md []",
                "Trip /Trip.md [\"a.png\"]",
                "  day /Trip/day.md []",
                "  index /Trip/index.md []",
                "A /A.md []",
                "b /b.md []",
                "Board /Board.canvas []",
                "note 2 /note 2.md []",
                "note 10 /note 10.md []",
            ]
        );
    }

    #[test]
    fn an_id_is_short_and_nobody_elses() {
        assert_eq!(id("a/b.md"), "/a/b.md");
        let long = "é".repeat(200);
        let ids = [id(&format!("{long}/a.md")), id(&format!("{long}/b.md"))];
        assert!(
            ids.iter().all(|id| id.chars().count() == LONGEST_ID),
            "{ids:?}"
        );
        assert_ne!(ids[0], ids[1]);
    }

    #[test]
    fn folders_in_folders_take_no_more_than_their_share() {
        let paths = vec![format!("{}b.md", "a/".repeat(2_000)); 1];
        let plan = Plan::of(
            &paths,
            &mut Held {
                bytes: 0,
                most: 64 << 20,
            },
        )
        .unwrap();
        assert_eq!(plan.leaves.len(), 2_001);
        assert_eq!(
            plan.leaves.iter().filter(|leaf| leaf.is_too_deep).count(),
            1_001
        );
        let refused = Plan::of(
            &paths,
            &mut Held {
                bytes: 0,
                most: 1 << 20,
            },
        );
        assert!(refused.is_err());
    }
}
