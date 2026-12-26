//! What one writer has written, and what every change makes of it. Next to the server, which has to come to
//! the same.

use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::Rng;
use zettel_api::PageId;

/// The writer's own name for a page: a number that is never used again.
type Key = u32;

#[derive(Debug, Clone)]
struct Written {
    /// `None` for one whose id was in an answer that never came. Nobody changes such a page.
    id: Option<PageId>,
    above: Option<Key>,
    title: String,
    is_restricted: bool,
    /// The page it went to the trash with.
    trashed_with: Option<Key>,
}

/// Everything in the space of one writer, and the groups they made.
#[derive(Debug, Clone, Default)]
pub(super) struct Book {
    name: String,
    next: Key,
    pages: BTreeMap<Key, Written>,
    groups: Vec<String>,
    /// The page of each, and its name.
    files: Vec<(Key, String)>,
}

/// One change. Each is possible with the book that it was made for.
#[derive(Debug, Clone, Copy)]
pub(super) enum Change {
    Write {
        below: Option<Key>,
    },
    Rename(Key),
    Move {
        page: Key,
        below: Option<Key>,
    },
    Restrict(Key),
    Inherit(Key),
    Trash(Key),
    Restore(Key),
    Delete(Key),
    Duplicate(Key),
    MakeGroup,
    /// A file, on this page.
    Upload(Key),
}

impl Book {
    /// How many values [`Book::think_of`] knows. Some mean the same, which is then done more often.
    pub(super) const KINDS: u32 = 22;
    /// Those below this are stored with one `COMMIT`. An upload takes room with one of its own first.
    pub(super) const OF_ONE_COMMIT: u32 = 20;

    pub(super) fn of(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            ..Self::default()
        }
    }

    /// What everything in it is called, with a number after it.
    pub(super) fn name(&self) -> &str {
        &self.name
    }

    /// The id of a page that a [`Change`] names.
    pub(super) fn id(&self, page: Key) -> PageId {
        self.pages[&page].id.unwrap()
    }

    /// The title of whatever is written or renamed next.
    pub(super) fn next_title(&self) -> String {
        format!("{}-{}", self.name, self.next)
    }

    /// Some change that is possible now.
    pub(super) fn change(&self, dice: &mut impl Rng) -> Change {
        loop {
            let kind = dice.next_u32() % Self::KINDS;
            if let Some(change) = self.think_of(kind, dice) {
                return change;
            }
        }
    }

    /// A change of this kind, if there is something to do it with.
    pub(super) fn think_of(&self, kind: u32, dice: &mut impl Rng) -> Option<Change> {
        let mut one_of = |fits: &dyn Fn(Key, &Written) -> bool| {
            let known = self.pages.iter().filter(|(_, page)| page.id.is_some());
            let fitting: Vec<Key> = known
                .filter(|(key, page)| fits(**key, page))
                .map(|(key, _)| *key)
                .collect();
            let at = usize::try_from(dice.next_u32()).unwrap();
            fitting.get(at.checked_rem(fitting.len())?).copied()
        };
        let is_live = |_: Key, page: &Written| page.trashed_with.is_none();
        let is_trashed = |key: Key, page: &Written| page.trashed_with == Some(key);
        Some(match kind {
            0 => Change::Write { below: None },
            1..=5 => Change::Write {
                below: Some(one_of(&is_live)?),
            },
            6 | 7 => Change::Rename(one_of(&is_live)?),
            8 | 9 => {
                let page = one_of(&is_live)?;
                let below = self.below(page);
                let goes = |key, it: &Written| is_live(key, it) && !below.contains(&key);
                Change::Move {
                    page,
                    below: one_of(&goes),
                }
            }
            10 | 11 => Change::Restrict(one_of(&|key, it| is_live(key, it) && !it.is_restricted)?),
            12 => Change::Inherit(one_of(&|key, it| is_live(key, it) && it.is_restricted)?),
            13 | 14 => Change::Trash(one_of(&is_live)?),
            15 | 16 => Change::Restore(one_of(&|key, it| {
                let above = it.above.map(|above| &self.pages[&above]);
                is_trashed(key, it) && above.is_none_or(|above| above.trashed_with.is_none())
            })?),
            17 => Change::Delete(one_of(&is_trashed)?),
            18 => Change::Duplicate(one_of(&is_live)?),
            19 => Change::MakeGroup,
            _ => Change::Upload(one_of(&is_live)?),
        })
    }

    /// The page and all that is below it, whatever has happened to it.
    fn below(&self, page: Key) -> BTreeSet<Key> {
        let mut all = BTreeSet::from([page]);
        loop {
            let more: Vec<Key> = self
                .pages
                .iter()
                .filter(|(key, page)| {
                    !all.contains(*key) && page.above.is_some_and(|above| all.contains(&above))
                })
                .map(|(key, _)| *key)
                .collect();
            if more.is_empty() {
                return all;
            }
            all.extend(more);
        }
    }

    /// The book after a change. `id` is that of a page which is new with it, if the answer says so.
    pub(super) fn after(&self, change: Change, id: Option<PageId>) -> Self {
        let mut next = self.clone();
        let title = self.next_title();
        next.next += 1;
        match change {
            Change::Write { below } => {
                let page = Written {
                    id,
                    above: below,
                    title,
                    is_restricted: false,
                    trashed_with: None,
                };
                next.pages.insert(self.next, page);
            }
            Change::Rename(page) => next.page(page).title = title,
            Change::Move { page, below } => next.page(page).above = below,
            Change::Restrict(page) => next.page(page).is_restricted = true,
            Change::Inherit(page) => next.page(page).is_restricted = false,
            Change::Trash(page) => {
                for below in self.below(page) {
                    next.page(below).trashed_with.get_or_insert(page);
                }
            }
            Change::Restore(page) => {
                for other in next.pages.values_mut() {
                    if other.trashed_with == Some(page) {
                        other.trashed_with = None;
                    }
                }
            }
            Change::Delete(page) => {
                let gone = self.below(page);
                next.pages.retain(|key, _| !gone.contains(key));
                next.files.retain(|(page, _)| !gone.contains(page));
            }
            Change::Duplicate(page) => next.copy(page, self.pages[&page].above, " (copy)"),
            Change::MakeGroup => next.groups.push(title),
            Change::Upload(page) => next.files.push((page, title)),
        }
        next
    }

    fn page(&mut self, page: Key) -> &mut Written {
        self.pages.get_mut(&page).unwrap()
    }

    /// Without what is in the trash, or below another page with an access list of its own.
    fn copy(&mut self, page: Key, above: Option<Key>, suffix: &str) {
        let copy = Written {
            id: None,
            above,
            title: format!("{}{suffix}", self.pages[&page].title),
            ..self.pages[&page].clone()
        };
        let key = self.next;
        self.next += 1;
        let below: Vec<Key> = self
            .pages
            .iter()
            .filter(|(_, it)| {
                it.above == Some(page) && it.trashed_with.is_none() && !it.is_restricted
            })
            .map(|(key, _)| *key)
            .collect();
        self.pages.insert(key, copy);
        for page in below {
            self.copy(page, Some(key), "");
        }
    }

    pub(super) fn live_pages(&self) -> usize {
        let pages = self.pages.values();
        pages.filter(|page| page.trashed_with.is_none()).count()
    }

    /// The same lines that [`PICTURE`] makes of the database.
    pub(super) fn picture(&self) -> Vec<String> {
        let title = |page: Option<Key>, none: &str| {
            page.map_or(none.to_owned(), |page| self.pages[&page].title.clone())
        };
        let pages = self.pages.values().map(|page| {
            let list = if page.is_restricted {
                "restricted"
            } else {
                "inherits"
            };
            let above = title(page.above, "the space");
            let trash = title(page.trashed_with, "nothing");
            format!("{} in {above}, {list}, trashed with {trash}", page.title)
        });
        let groups = self.groups.iter();
        let groups = groups.flat_map(|name| [format!("group {name}"), format!("logged {name}")]);
        let files = self.files.iter().map(|(page, name)| {
            let page = &self.pages[page].title;
            format!("file {name} on {page}, whole")
        });
        let mut lines: Vec<String> = pages.chain(groups).chain(files).collect();
        lines.sort();
        lines
    }
}

/// Of the space `$1`, and the groups whose names begin with `$2`: one line for each thing that is stored.
pub(super) const PICTURE: &str = "
    SELECT p.title || ' in ' || coalesce(above.title, 'the space') || ', '
        || CASE WHEN l.page_id IS DISTINCT FROM p.id THEN 'inherits'
                WHEN l.inherits_from IS NULL THEN 'restricted' ELSE 'extended' END
        || ', trashed with ' || coalesce(root.title, 'nothing')
      FROM pages p
      JOIN access_lists l ON l.id = p.access_list_id
      LEFT JOIN pages above ON above.id = p.parent_id
      LEFT JOIN pages root ON root.id = p.trash_root_id
     WHERE p.space_id = $1::uuid
    UNION ALL
    SELECT 'file ' || f.name || ' on ' || p.title || CASE
           WHEN b.size_bytes = (SELECT sum(octet_length(c.data)) FROM blob_chunks c WHERE c.blob_id = b.id)
           THEN ', whole' ELSE ', in part' END
      FROM files f JOIN pages p ON p.id = f.page_id JOIN blobs b ON b.id = f.blob_id
     WHERE p.space_id = $1::uuid
    UNION ALL
    SELECT 'group ' || name FROM groups WHERE starts_with(name, $2 || '-')
    UNION ALL
    SELECT 'logged ' || detail FROM audit_log
     WHERE action = 'group_created' AND starts_with(detail, $2 || '-')";
