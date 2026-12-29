//! What one writer has written, and what every change makes of it. Next to the server, which has to come to
//! the same.

use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::Rng;
use zettel_api::{PageId, TagId};

use super::assistant::{AiChange, New, Notes};

/// The writer's own name for a page or a tag: a number that is never used again.
type Key = u32;

#[derive(Debug, Clone)]
struct Written {
    /// `None` for one whose id was in an answer that never came. Nobody changes such a page.
    id: Option<PageId>,
    above: Option<Key>,
    title: String,
    is_restricted: bool,
    /// Whether everybody can read it by a link of its own.
    is_public: bool,
    /// The page it went to the trash with.
    trashed_with: Option<Key>,
    tags: BTreeSet<Key>,
    /// The lines on it.
    text: Vec<String>,
    /// What its oldest version is called.
    version: Option<String>,
}

#[derive(Debug, Clone)]
struct WrittenTag {
    /// `None` as for a page.
    id: Option<TagId>,
    name: String,
}

/// What is new with a change, by the id that the answer says.
#[derive(Debug, Clone, Copy)]
pub(super) enum Made {
    Page(PageId),
    Tag(TagId),
    /// A connection to a provider, or a conversation.
    Assistant(New),
}

/// Everything in the space of one writer, and the groups and tags they made.
#[derive(Debug, Clone, Default)]
pub(super) struct Book {
    name: String,
    next: Key,
    pages: BTreeMap<Key, Written>,
    tags: BTreeMap<Key, WrittenTag>,
    groups: Vec<String>,
    /// The page of each, and its name.
    files: Vec<(Key, String)>,
    /// The page of each thread of comments, what its comment says, whether the person whom it mentions
    /// could read the page then, and so was told, and what it is about.
    comments: Vec<(Key, String, bool, About)>,
    assistant: Notes,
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
    Publish(Key),
    TakeBack(Key),
    Trash(Key),
    Restore(Key),
    Delete(Key),
    Duplicate(Key),
    MakeGroup,
    Tag(TagChange),
    Assistant(AiChange),
    /// A file, on this page.
    Upload(Key),
    /// One more line at its end.
    Text(Key),
    /// A name for its oldest version.
    NameVersion(Key),
    /// A new thread of comments on this page, which mentions the one who only reads the space.
    Comment(Key),
    /// Such a thread about the words of this page, which the server marks for it.
    CommentWords(Key),
}

/// What a thread of comments is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum About {
    Page,
    /// All the text that the page had then.
    Words,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum TagChange {
    Make,
    Rename(Key),
    Delete(Key),
    Put { page: Key, tag: Key },
    TakeOff { page: Key, tag: Key },
}

/// What is written on a page for a title: see [`PICTURE`].
/// The most lines of a page that a comment of theirs is about, and the most such threads on one page: fewer
/// than the server allows, which counts letters, pieces of text and the threads on one letter.
const WORDS_LINES: usize = 20;
const WORDS_THREADS: usize = 10;

pub(super) fn line_of(title: &str) -> String {
    format!("{title} is a line")
}

impl Book {
    /// How many values [`Book::think_of`] knows. Some mean the same, which is then done more often.
    pub(super) const KINDS: u32 = 48;
    /// Those below this are stored with one `COMMIT`. An upload takes room with one of its own first, and the
    /// text of a page is stored by its room, which does so again until it knows how that went.
    pub(super) const OF_ONE_COMMIT: u32 = 42;
    /// From here they are about tags, and from there to that one about the assistant.
    const OF_TAGS: u32 = 24;
    const OF_THE_ASSISTANT: u32 = 33;

    /// After those below this, nothing more is stored. From the text of a page something is made some time later.
    pub(super) const OVER_WITH_THE_ANSWER: u32 = 44;

    /// `assistant` is what they have made of the assistant before they write anything.
    pub(super) fn of(name: &str, assistant: Notes) -> Self {
        Self {
            name: name.to_owned(),
            assistant,
            ..Self::default()
        }
    }

    pub(super) fn assistant(&self) -> &Notes {
        &self.assistant
    }

    /// What everything in it is called, with a number after it.
    pub(super) fn name(&self) -> &str {
        &self.name
    }

    /// The id of a page that a [`Change`] names.
    pub(super) fn id(&self, page: Key) -> PageId {
        self.pages[&page].id.unwrap()
    }

    /// The id of a tag that a [`Change`] names.
    pub(super) fn tag_id(&self, tag: Key) -> TagId {
        self.tags[&tag].id.unwrap()
    }

    /// The title of whatever is written or renamed next.
    pub(super) fn next_title(&self) -> String {
        format!("{}-{}", self.name, self.next)
    }

    /// Some change that is possible now, of a kind below `kinds`.
    pub(super) fn change(&self, kinds: u32, dice: &mut impl Rng) -> Change {
        loop {
            let kind = dice.next_u32() % kinds;
            if let Some(change) = self.think_of(kind, dice) {
                return change;
            }
        }
    }

    /// A change of this kind, if there is something to do it with.
    pub(super) fn think_of(&self, kind: u32, dice: &mut impl Rng) -> Option<Change> {
        if (Self::OF_THE_ASSISTANT..Self::OF_ONE_COMMIT).contains(&kind) {
            let change = self.assistant.think_of(kind - Self::OF_THE_ASSISTANT, dice);
            return change.map(Change::Assistant);
        }
        if (Self::OF_TAGS..Self::OF_THE_ASSISTANT).contains(&kind) {
            return self
                .think_of_tags(kind - Self::OF_TAGS, dice)
                .map(Change::Tag);
        }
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
            20 | 21 => Change::Publish(one_of(&|key, it| is_live(key, it) && !it.is_public)?),
            22 => Change::TakeBack(one_of(&|key, it| is_live(key, it) && it.is_public)?),
            23 => Change::Comment(one_of(&is_live)?),
            42 | 43 => Change::Upload(one_of(&is_live)?),
            // The server keeps the first version soon after the first text.
            46 => Change::NameVersion(one_of(&|key, it| is_live(key, it) && !it.text.is_empty())?),
            // Its room stores the mark, and with it that the thread is there.
            47 => Change::CommentWords(one_of(&|key, it| {
                is_live(key, it) && self.takes_comment(key, it)
            })?),
            _ => Change::Text(one_of(&is_live)?),
        })
    }

    fn think_of_tags(&self, kind: u32, dice: &mut impl Rng) -> Option<TagChange> {
        let known = self.tags.iter().filter(|(_, tag)| tag.id.is_some());
        let known: Vec<Key> = known.map(|(key, _)| *key).collect();
        let pages = self.pages.iter();
        let pages = pages.filter(|(_, page)| page.id.is_some() && page.trashed_with.is_none());
        // Every tag with every page that has it, or does not.
        let pairs = |has: bool| -> Vec<(Key, Key)> {
            let with_each = pages.clone().flat_map(|(key, page)| {
                let tags = known
                    .iter()
                    .filter(move |tag| page.tags.contains(*tag) == has);
                tags.map(move |tag| (*key, *tag))
            });
            with_each.collect()
        };
        let at = usize::try_from(dice.next_u32()).unwrap();
        let one = || known.get(at.checked_rem(known.len())?).copied();
        let pair = |has| {
            let pairs = pairs(has);
            pairs.get(at.checked_rem(pairs.len())?).copied()
        };
        Some(match kind {
            0 | 1 => TagChange::Make,
            2..=5 => {
                let (page, tag) = pair(false)?;
                TagChange::Put { page, tag }
            }
            6 => {
                let (page, tag) = pair(true)?;
                TagChange::TakeOff { page, tag }
            }
            7 => TagChange::Rename(one()?),
            _ => TagChange::Delete(one()?),
        })
    }

    /// Whether a public link may show what is put there: a page there or above has one.
    pub(super) fn is_public_at(&self, place: Option<Key>) -> bool {
        let mut at = place;
        while let Some(page) = at.map(|key| &self.pages[&key]) {
            if page.is_public {
                return true;
            }
            at = page.above;
        }
        false
    }

    /// Whether a public link may show the page if it were not restricted, or not in the trash.
    pub(super) fn is_below_public(&self, page: Key) -> bool {
        self.is_public_at(self.pages[&page].above)
    }

    /// Whether whoever reads the space reads the page: neither it nor a page above it is restricted.
    fn is_open(&self, page: Key) -> bool {
        let mut at = Some(page);
        while let Some(page) = at.map(|key| &self.pages[&key]) {
            if page.is_restricted {
                return false;
            }
            at = page.above;
        }
        true
    }

    /// Whether all the text of this page takes one more thread of comments: there is some, a comment may be
    /// about as much, and its words do not have as many threads as words may have.
    fn takes_comment(&self, key: Key, page: &Written) -> bool {
        let about_words =
            |(on, .., about): &&(Key, String, bool, About)| *on == key && *about == About::Words;
        let threads = self.comments.iter().filter(about_words).count();
        (1..=WORDS_LINES).contains(&page.text.len()) && threads < WORDS_THREADS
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

    /// The book after a change. `made` is what is new with it, if the answer says so.
    pub(super) fn after(&self, change: Change, made: Option<Made>) -> Self {
        let mut next = self.clone();
        let title = self.next_title();
        next.next += 1;
        match change {
            Change::Write { below } => {
                let page = Written {
                    id: match made {
                        Some(Made::Page(id)) => Some(id),
                        Some(Made::Tag(_) | Made::Assistant(_)) | None => None,
                    },
                    above: below,
                    title,
                    is_restricted: false,
                    is_public: false,
                    trashed_with: None,
                    tags: BTreeSet::new(),
                    text: Vec::new(),
                    version: None,
                };
                next.pages.insert(self.next, page);
            }
            Change::Rename(page) => next.page(page).title = title,
            Change::Move { page, below } => next.page(page).above = below,
            Change::Restrict(page) => next.page(page).is_restricted = true,
            Change::Inherit(page) => next.page(page).is_restricted = false,
            Change::Publish(page) => next.page(page).is_public = true,
            Change::TakeBack(page) => next.page(page).is_public = false,
            Change::Trash(page) => {
                for below in self.below(page) {
                    let below = next.page(below);
                    below.trashed_with.get_or_insert(page);
                    // Its link ends, and does not come back with it.
                    below.is_public = false;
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
                next.comments.retain(|(page, ..)| !gone.contains(page));
            }
            Change::Duplicate(page) => next.copy(page, self.pages[&page].above, " (copy)"),
            Change::MakeGroup => next.groups.push(title),
            Change::Tag(change) => next.change_tags(change, title, made),
            Change::Assistant(change) => {
                let made = match made {
                    Some(Made::Assistant(new)) => Some(new),
                    Some(Made::Page(_) | Made::Tag(_)) | None => None,
                };
                next.assistant.change(change, self.next, title, made);
            }
            Change::Upload(page) => next.files.push((page, title)),
            Change::Text(page) => next.page(page).text.push(title),
            Change::NameVersion(page) => next.page(page).version = Some(title),
            // Nobody here writes as many as an inbox keeps of one writer.
            Change::Comment(page) => {
                let thread = (page, title, self.is_open(page), About::Page);
                next.comments.push(thread);
            }
            Change::CommentWords(page) => {
                let thread = (page, title, self.is_open(page), About::Words);
                next.comments.push(thread);
            }
        }
        next
    }

    /// `name` is for a tag that is new or gets another one.
    fn change_tags(&mut self, change: TagChange, name: String, made: Option<Made>) {
        // The number that was next before this change.
        let key = self.next - 1;
        match change {
            TagChange::Make => {
                let id = match made {
                    Some(Made::Tag(id)) => Some(id),
                    Some(Made::Page(_) | Made::Assistant(_)) | None => None,
                };
                self.tags.insert(key, WrittenTag { id, name });
            }
            TagChange::Rename(tag) => {
                self.tags.entry(tag).and_modify(|tag| tag.name = name);
            }
            TagChange::Delete(tag) => {
                self.tags.remove(&tag);
                for page in self.pages.values_mut() {
                    page.tags.remove(&tag);
                }
            }
            TagChange::Put { page, tag } => {
                self.page(page).tags.insert(tag);
            }
            TagChange::TakeOff { page, tag } => {
                self.page(page).tags.remove(&tag);
            }
        }
    }

    fn page(&mut self, page: Key) -> &mut Written {
        self.pages.get_mut(&page).unwrap()
    }

    /// With its text and without its versions. Without what is in the trash, or below another page with an access list of its own, and
    /// without tags and the files that the text does not show.
    fn copy(&mut self, page: Key, above: Option<Key>, suffix: &str) {
        let copy = Written {
            id: None,
            above,
            title: format!("{}{suffix}", self.pages[&page].title),
            is_public: false,
            tags: BTreeSet::new(),
            version: None,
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
        let tags = self.tags.values().map(|tag| format!("tag {}", tag.name));
        let on_pages = self.pages.values().flat_map(|page| {
            let names = page.tags.iter().map(|tag| &self.tags[tag].name);
            names.map(|name| format!("tag {name} on {}", page.title))
        });
        let tags = tags.chain(on_pages);
        let files = self.files.iter().map(|(page, name)| {
            let page = &self.pages[page].title;
            format!("file {name} on {page}, whole")
        });
        let comments = self.comments.iter().map(|(page, says, is_told, about)| {
            let (page, told) = (&self.pages[page].title, u8::from(*is_told));
            let about = match about {
                About::Page => "",
                About::Words => ", on its words",
            };
            format!("comment {says} on {page}, told {told}{about}")
        });
        let files = files.chain(comments);
        let text = self.pages.values().flat_map(|page| {
            let lines = page.text.iter();
            lines.map(|line| format!("text {line} on {}", page.title))
        });
        let versions = self.pages.values().filter_map(|page| {
            let name = page.version.as_ref()?;
            Some(format!("version {name} of {}", page.title))
        });
        let public = self.pages.values().filter(|page| page.is_public);
        let public = public.map(|page| format!("public {}", page.title));
        let pages = pages.chain(public).chain(versions);
        let lines = pages.chain(groups).chain(tags).chain(files).chain(text);
        let mut lines: Vec<String> = lines.chain(self.assistant.picture()).collect();
        lines.sort();
        lines
    }
}

/// Of the space `$1`, and the groups and tags whose names begin with `$2`: one line for each thing that is stored.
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
    -- A thread about words is there once its mark is stored, and the document of its page has the mark, which
    -- names the thread. One whose mark was never stored is not there, and nothing of it counts.
    SELECT 'comment ' || (c.body -> 0 ->> 'text') || ' on ' || p.title || ', told '
        || (SELECT count(*) FROM notifications n WHERE n.workspace_id = c.workspace_id AND n.comment_id = c.id)
        || CASE WHEN t.anchor = 'page' THEN ''
                WHEN t.marked_seq IS NULL THEN ', not there, with a mark'
                WHEN mark.is_stored THEN ', on its words' ELSE ', on words without a mark' END
      FROM comments c JOIN pages p ON p.id = c.page_id
      JOIN comment_threads t ON t.workspace_id = c.workspace_id AND t.id = c.thread_id
      CROSS JOIN LATERAL (
           SELECT EXISTS (
               SELECT FROM page_doc d
                WHERE d.page_id = p.id
                  AND (position(t.id::text IN encode(d.snapshot, 'escape')) > 0 OR EXISTS (
                       SELECT FROM page_doc_update u
                        WHERE u.page_id = d.page_id AND u.generation = d.generation AND u.seq > d.snapshot_seq
                          AND position(t.id::text IN encode(u.data, 'escape')) > 0))) AS is_stored) mark
     WHERE p.space_id = $1::uuid AND (t.anchor = 'page' OR t.marked_seq IS NOT NULL OR mark.is_stored)
    UNION ALL
    -- A document has the words as they are, between other bytes.
    SELECT 'text ' || line[1] || ' on ' || p.title
      FROM pages p JOIN page_doc d ON d.page_id = p.id
      CROSS JOIN LATERAL (
           SELECT encode(d.snapshot, 'escape') AS bytes
           UNION ALL
           SELECT encode(u.data, 'escape') FROM page_doc_update u
            WHERE u.page_id = d.page_id AND u.generation = d.generation AND u.seq > d.snapshot_seq) kept
      CROSS JOIN LATERAL regexp_matches(kept.bytes, '(' || $2 || '-[0-9]+) is a line', 'g') line
     WHERE p.space_id = $1::uuid
    UNION ALL
    SELECT 'version ' || r.name || ' of ' || p.title FROM page_revision r JOIN pages p ON p.id = r.page_id
     WHERE p.space_id = $1::uuid AND r.name IS NOT NULL
    UNION ALL
    SELECT 'public ' || p.title FROM public_links l JOIN pages p ON p.id = l.page_id
     WHERE p.space_id = $1::uuid
    UNION ALL
    SELECT 'group ' || name FROM groups WHERE starts_with(name, $2 || '-')
    UNION ALL
    SELECT 'logged ' || detail FROM audit_log
     WHERE action = 'group_created' AND starts_with(detail, $2 || '-')
    UNION ALL
    SELECT 'tag ' || name FROM property_options WHERE starts_with(name, $2 || '-')
    UNION ALL
    SELECT 'tag ' || o.name || ' on ' || p.title FROM property_values v
      JOIN property_options o ON o.id = v.option_id
      JOIN pages p ON p.id = v.page_id
     WHERE p.space_id = $1::uuid";
