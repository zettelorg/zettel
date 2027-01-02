//! What the pages of an export are, once everything was read: each with its id, its place and its files.

use std::collections::HashMap;

use time::OffsetDateTime;

use super::cells::Hint;
use super::days::days;
use super::plan::Format;
use super::read::{Reading, made_of, note_id};
use super::tables::{RawTable, Table};
use super::{NotionExport, NotionKind, NotionSheet};
use crate::archive::EntryPath;
use crate::error::ImportError;
use crate::html::PageHead;
use crate::text::cut;
use crate::tree::{AttachmentId, BodyFormat, MadeNote, NoteId, NoteTree, PER_FILE};

/// When a page was made and edited last, by the properties that Notion fills in itself.
fn times(head: &PageHead) -> Option<(OffsetDateTime, OffsetDateTime)> {
    let of = |wanted: &str| {
        let mut said = head.properties.iter();
        let (.., cell) = said.find(|(_, class, _)| class.split(' ').any(|it| it == wanted))?;
        Some(days(&cell.text)?.0.moment())
    };
    let made = of("property-row-created_time");
    let edited = of("property-row-last_edited_time");
    made.or(edited).zip(edited.or(made))
}

/// What a page says in its properties, but for its title.
fn properties(head: &PageHead) -> Vec<(String, String)> {
    let said = head.properties.iter();
    let said = said.filter(|(_, class, raw)| Hint::of(class) != Hint::Title && !raw.is_empty());
    said.map(|(name, _, raw)| (name.clone(), raw.text.trim().to_owned()))
        .collect()
}

impl<R> Reading<R> {
    fn path(&self, at: usize) -> Option<EntryPath> {
        self.paths.get(at).cloned()
    }

    /// What a file is known by: the way to it, as with a folder of notes.
    fn file(&self, at: usize) -> Option<(AttachmentId, EntryPath)> {
        let entry = self.path(at)?;
        let inner = entry.as_str().get(self.root..).unwrap_or_default();
        Some((AttachmentId::parse(&made_of(inner)).ok()?, entry))
    }

    /// The id that a page says of itself, or that its file has, or one that is made of its name.
    fn own_id(&self, place: usize) -> String {
        let of_head = self.said.get(place).and_then(|said| said.head.id.clone());
        let draft = self.plan.drafts.get(place);
        let own = of_head.or_else(|| draft?.id.clone());
        own.unwrap_or_else(|| made_of(draft.map_or("", |draft| &draft.stem)))
    }

    /// The way to a page in the export, which no other one has. A row without a file has that of its database, and an id that is made
    /// of its title.
    fn way(&self, place: usize) -> (&str, bool) {
        let draft = self.plan.drafts.get(place);
        match draft {
            Some(draft) if !draft.stem.is_empty() => (&draft.stem, true),
            _ => {
                let above = draft.and_then(|draft| self.plan.drafts.get(draft.parent?));
                (above.map_or("", |above| &above.stem), false)
            }
        }
    }

    /// The same page can be in an export twice, and one of them keeps the id: the one with the least way to it. Where the two
    /// are in the archive says nothing, because in the next export that can be different, and its pages have to be found again.
    fn keepers(&self) -> HashMap<String, usize> {
        let mut keepers: HashMap<String, usize> = HashMap::new();
        for place in 0..self.plan.drafts.len() {
            let keeper = keepers.entry(self.own_id(place)).or_insert(place);
            if self.way(place) < self.way(*keeper) {
                *keeper = place;
            }
        }
        keepers
    }

    pub(super) fn finish(
        mut self,
        tables: Vec<(usize, RawTable)>,
        (most_title, hidden): (usize, usize),
    ) -> Result<NotionExport<R>, ImportError> {
        let order = self.plan.in_order();
        // What files there are for each page, and those of nobody at the end.
        let mut files: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
        for (at, owner) in &self.plan.files {
            self.held.add(PER_FILE)?;
            files.entry(*owner).or_default().push(*at);
        }
        let table_of: HashMap<usize, usize> = tables
            .iter()
            .enumerate()
            .map(|(at, (place, _))| (*place, at))
            .collect();
        let keepers = self.keepers();
        let (mut made, mut sheets) = (Vec::new(), Vec::new());
        for (place, parent, is_too_deep) in order {
            let Some(draft) = self.plan.drafts.get(place) else {
                continue;
            };
            let said = self.said.get(place);
            let own = self.own_id(place);
            let id = match keepers.get(&own) == Some(&place) {
                true => own,
                false => made_of(&format!("{own}\n{}", self.way(place).0)),
            };
            let title = said.and_then(|said| said.title.clone());
            let title = title.filter(|title| !title.is_empty());
            let title = title.unwrap_or_else(|| draft.name.clone());
            let short = cut(&title, most_title);
            let of_page = files.remove(&Some(place)).unwrap_or_default();
            made.push(MadeNote {
                id: note_id(&id)?,
                parent,
                title: short.unwrap_or(&title).to_owned(),
                format: match draft.text {
                    Some((_, Format::Markdown)) => BodyFormat::Other("markdown".to_owned()),
                    Some((_, Format::Html)) | None => BodyFormat::Html,
                },
                text: draft.text.and_then(|(at, _)| self.path(at)),
                also: draft
                    .tables
                    .iter()
                    .filter_map(|at| self.path(*at))
                    .collect(),
                files: of_page.iter().filter_map(|at| self.file(*at)).collect(),
            });
            let row = draft
                .parent
                .and_then(|above| table_of.get(&above))
                .copied()
                .zip(draft.row);
            sheets.push(NotionSheet {
                kind: match (table_of.get(&place), row) {
                    (Some(table), _) => NotionKind::Database(*table),
                    (None, Some((table, row))) => NotionKind::Row(table, row),
                    (None, None) if draft.text.is_none() => NotionKind::Folder,
                    (None, None) => NotionKind::Page,
                },
                icon: said.and_then(|said| said.head.icon.clone()),
                times: said.and_then(|said| times(&said.head)),
                is_too_deep,
                is_unread: said.is_some_and(|said| said.is_unread),
                long_title: short.is_some().then_some(title),
                title_links: said.map_or_else(Vec::new, |said| said.head.title_links.clone()),
                says: said
                    .filter(|_| row.is_none() || table_of.contains_key(&place))
                    .map_or_else(Vec::new, |said| properties(&said.head)),
            });
        }
        let loose = files.remove(&None).unwrap_or_default();
        // In the order of their names, as all files: where they are in the archive says nothing of which page this is.
        let loose: Vec<_> = loose.iter().filter_map(|at| self.file(*at)).collect();
        if !loose.is_empty() {
            let all: Vec<&str> = loose.iter().map(|(id, _)| id.as_str()).collect();
            made.push(MadeNote {
                id: note_id(&made_of(&all.join("\n")))?,
                parent: None,
                title: "Files".to_owned(),
                format: BodyFormat::Html,
                text: None,
                also: Vec::new(),
                files: loose,
            });
            sheets.push(NotionSheet {
                kind: NotionKind::Files,
                icon: None,
                times: None,
                is_too_deep: false,
                is_unread: false,
                long_title: None,
                title_links: Vec::new(),
                says: Vec::new(),
            });
        }
        let mut by_title: HashMap<(usize, String), Option<usize>> = HashMap::new();
        for (place, (one, sheet)) in made.iter().zip(&sheets).enumerate() {
            if let (NotionKind::Database(_), Some(above)) = (sheet.kind, one.parent) {
                self.held.add(96 + one.title.len())?;
                let same = by_title.entry((above, one.title.clone()));
                same.and_modify(|same| *same = None).or_insert(Some(place));
            }
        }
        let tree = NoteTree::made(made, self.held.bytes());
        let find = |id: &str| tree.place(&NoteId::parse(id).ok()?);
        let tables = tables
            .into_iter()
            .map(|(_, raw)| Table::of(raw, &find))
            .collect();
        Ok(NotionExport {
            archive: self.archive,
            tree,
            sheets,
            tables,
            by_title,
            most_of_page: self.most_of_page,
            hidden,
        })
    }
}
