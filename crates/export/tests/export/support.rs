use std::collections::BTreeMap;
use std::io::{Cursor, Read as _};

use uuid::Uuid;
use zettel_api::{
    AboutPage, AccessLevel, Block, BlockColor, DisplayName, EditedThrough, Editor, ExportFormat,
    FileId, FileKind, FileName, OtherName, Page, PageId, PageKind, PageNode, PageProperty,
    PageState, PageTitle, Person, PlaceNow, Placement, Position, Space, SpaceAssistant, SpaceId,
    SpaceKind, SpaceName, StoredFile, Tag, TagId, TagName, Timestamp, UserId, WorkspaceId,
    WorkspaceName, with_place,
};
use zettel_doc::markdown::Names;
use zettel_export::{
    Archive, Closing, DatabaseRecord, Exported, Head, Leaf, PageContent, PageData, Plan,
    ThreadRecord, Threads, WorkspaceRecord,
};

pub(crate) fn page_id(number: u128) -> PageId {
    PageId(Uuid::from_u128(number))
}

pub(crate) fn space_id(number: u128) -> SpaceId {
    SpaceId(Uuid::from_u128(number))
}

pub(crate) fn file_id(number: u128) -> FileId {
    FileId(Uuid::from_u128(number))
}

pub(crate) fn user_id(number: u128) -> UserId {
    UserId(Uuid::from_u128(number))
}

pub(crate) fn tag_id(number: u128) -> TagId {
    TagId(Uuid::from_u128(number))
}

pub(crate) fn at() -> Timestamp {
    serde_json::from_str("\"2026-12-27T10:00:00.000000Z\"").unwrap()
}

pub(crate) fn title(text: &str) -> PageTitle {
    PageTitle::try_from(text.to_owned()).unwrap()
}

fn other_name(text: &str) -> OtherName {
    OtherName::try_from(text.to_owned()).unwrap()
}

pub(crate) fn person(number: u128, name: &str) -> Person {
    Person {
        user_id: user_id(number),
        display_name: DisplayName::try_from(name.to_owned()).unwrap(),
    }
}

/// Who has edited every page of these tests last: Ana, through an AI client.
pub(crate) fn edited_by_ana() -> Editor {
    Editor {
        person: person(9, "Ana"),
        through: Some(EditedThrough::Mcp { token: None }),
    }
}

/// One page of a workspace, and all that is read of it when its turn comes.
#[derive(Debug, Clone)]
pub(crate) struct Sheet {
    pub(crate) id: PageId,
    pub(crate) space: Option<SpaceId>,
    pub(crate) above: Option<PageId>,
    pub(crate) title: String,
    pub(crate) content: PageContent,
    pub(crate) tags: Vec<TagId>,
    pub(crate) other_names: Vec<String>,
    /// Each with its bytes.
    pub(crate) files: Vec<(FileId, String, Vec<u8>)>,
    pub(crate) names: Names,
    /// It is in the tree, and not there any more when it is to be written.
    pub(crate) gone: bool,
    /// Those of its files whose bytes are not there when their turn comes.
    pub(crate) lost: Vec<FileId>,
    pub(crate) properties: Vec<PageProperty>,
    pub(crate) database: Option<DatabaseRecord>,
    /// Its threads of comments, which are written one after the other.
    pub(crate) threads: Vec<ThreadRecord>,
    /// The people whom its comments mention, as the reader knows them.
    pub(crate) mentioned: Vec<Person>,
}

impl Sheet {
    pub(crate) fn new(number: u128, above: Option<u128>, name: &str, blocks: Vec<Block>) -> Self {
        Self {
            id: page_id(number),
            space: Some(space_id(1)),
            above: above.map(page_id),
            title: name.to_owned(),
            content: PageContent::Whole { blocks },
            tags: Vec::new(),
            other_names: Vec::new(),
            files: Vec::new(),
            names: Names::default(),
            gone: false,
            lost: Vec::new(),
            properties: Vec::new(),
            database: None,
            threads: Vec::new(),
            mentioned: Vec::new(),
        }
    }

    fn leaf(&self, position: usize) -> Leaf {
        Leaf {
            id: self.id,
            space: self.space,
            above: self.above,
            position: Some(Position::try_from(format!("a{position:05}")).unwrap()),
            title: title(&self.title),
        }
    }

    pub(crate) fn data(&self) -> PageData {
        let placement = match self.above {
            Some(parent_id) => Placement::Child { parent_id },
            None => Placement::Root,
        };
        let place = PlaceNow::new(placement, self.space);
        let node = with_place!(place; PageNode {
            id: self.id,
            title: title(&self.title),
            kind: PageKind::Page,
            sort_key: None,
            other_names: self
                .other_names
                .iter()
                .map(|name| other_name(name))
                .collect(),
            icon: None,
            level: AccessLevel::View,
            updated_at: at(),
            edited_by: Some(edited_by_ana()),
            is_public: false,
        });
        let file = |(id, name, bytes): &(FileId, String, Vec<u8>)| StoredFile {
            id: *id,
            name: FileName::try_from(name.clone()).unwrap(),
            kind: FileKind::Image,
            size_bytes: u32::try_from(bytes.len()).unwrap(),
        };
        PageData {
            properties: self.properties.clone(),
            database: self.database.clone(),
            page: Page::new(
                node,
                AboutPage {
                    state: PageState::Live,
                    created_by: Some(person(9, "Ana")),
                    created_at: at(),
                    path: Vec::new(),
                    url: String::new(),
                },
            ),
            tags: self.tags.clone(),
            files: self.files.iter().map(file).collect(),
            content: self.content.clone(),
            names: self.names.clone(),
            threads: if self.threads.is_empty() {
                Threads::None
            } else {
                Threads::Follow
            },
        }
    }
}

/// An open thread about the whole page, in which Ana says these words three times.
pub(crate) fn thread(number: u128, words: &str) -> ThreadRecord {
    let comment = |nth: u128| {
        serde_json::json!({
            "id": Uuid::from_u128(number * 10 + nth),
            "by": { "kind": "person", "person": person(9, "Ana"), "through": null },
            "said": { "kind": "text", "text": [{ "type": "text", "text": words, "marks": [] }] },
            "created_at": at(),
            "edited_at": null,
        })
    };
    let thread = serde_json::json!({
        "id": Uuid::from_u128(number),
        "anchor": { "kind": "page" },
        "status": { "state": "open" },
        "comments": [comment(1), comment(2), comment(3)],
    });
    serde_json::from_value(thread).unwrap()
}

pub(crate) fn space(number: u128, name: &str) -> Space {
    Space {
        id: space_id(number),
        kind: SpaceKind::Team,
        name: SpaceName::try_from(name.to_owned()).unwrap(),
        icon: None,
        sort_key: Position::try_from(format!("a{number}")).unwrap(),
        level: AccessLevel::View,
        assistant: SpaceAssistant::Open,
    }
}

pub(crate) fn tag(number: u128, name: &str) -> Tag {
    Tag {
        id: tag_id(number),
        name: TagName::try_from(name.to_owned()).unwrap(),
        color: BlockColor::Green,
    }
}

/// What an export is made for.
#[derive(Debug, Clone)]
pub(crate) struct Setting {
    pub(crate) exported: Exported,
    pub(crate) format: ExportFormat,
    pub(crate) workspace: String,
    pub(crate) spaces: Vec<Space>,
    pub(crate) tags: Vec<Tag>,
}

impl Setting {
    pub(crate) fn new(format: ExportFormat) -> Self {
        Self {
            exported: Exported::Workspace,
            format,
            workspace: "Family".to_owned(),
            spaces: vec![space(1, "General")],
            tags: Vec::new(),
        }
    }

    pub(crate) fn archive(&self, sheets: &[Sheet]) -> Archive {
        let leaves = sheets
            .iter()
            .enumerate()
            .map(|(position, sheet)| sheet.leaf(position));
        let spaces: Vec<_> = self
            .spaces
            .iter()
            .map(|it| (it.id, it.name.clone()))
            .collect();
        let plan = Plan::new(self.exported, self.format, &spaces, leaves.collect());
        let head = Head {
            exported: self.exported,
            workspace: WorkspaceRecord {
                id: WorkspaceId(Uuid::from_u128(77)),
                name: WorkspaceName::try_from(self.workspace.clone()).unwrap(),
            },
            spaces: self.spaces.clone(),
            tags: self.tags.clone(),
            exported_at: at(),
            app_version: "1.2.3".to_owned(),
        };
        Archive::new(plan, head)
    }
}

/// Makes the whole archive the way a server does: a page, its threads one by one, its files in pieces, the next
/// page, the end. `taken` gets every piece as it comes.
pub(crate) fn drive(mut archive: Archive, sheets: &[Sheet], mut taken: impl FnMut(Vec<u8>)) {
    let mut taken = |archive: &mut Archive| {
        let pieces = std::iter::from_fn(|| Some(archive.take()).filter(|piece| !piece.is_empty()));
        pieces.for_each(&mut taken);
    };
    let mut number = 0;
    while let Some((place, id)) = archive.plan().at(number) {
        number += 1;
        let sheet = sheets.iter().find(|sheet| sheet.id == id).unwrap();
        if sheet.gone {
            archive.gone(place);
            continue;
        }
        let files = archive.page(place, sheet.data()).unwrap();
        taken(&mut archive);
        if !sheet.threads.is_empty() {
            archive.name(sheet.mentioned.clone());
            for thread in &sheet.threads {
                archive.thread(thread).unwrap();
                taken(&mut archive);
            }
            archive.threads_end().unwrap();
            taken(&mut archive);
        }
        for file in files {
            if sheet.lost.contains(&file.file.id) {
                archive.file_lost(place, &file);
                continue;
            }
            let (_, _, bytes) = sheet
                .files
                .iter()
                .find(|(id, ..)| *id == file.file.id)
                .unwrap();
            archive.file_start(&file).unwrap();
            for piece in bytes.chunks(1000) {
                archive.file_piece(piece).unwrap();
                taken(&mut archive);
            }
            archive.file_end().unwrap();
        }
    }
    loop {
        let closing = archive.close().unwrap();
        taken(&mut archive);
        if closing == Closing::Done {
            break;
        }
    }
}

/// The archive in one piece.
pub(crate) fn written(setting: &Setting, sheets: &[Sheet]) -> Vec<u8> {
    let mut bytes = Vec::new();
    drive(setting.archive(sheets), sheets, |piece| bytes.extend(piece));
    bytes
}

/// What another program finds in the archive: each entry by its name, in the order of the archive.
pub(crate) fn unpacked(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let entries = archive.len();
    let entry = |number: usize| {
        let mut entry = archive.by_index(number).unwrap();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        (entry.name().unwrap().into_owned(), bytes)
    };
    (0..entries).map(entry).collect()
}

pub(crate) fn texts(bytes: &[u8]) -> BTreeMap<String, String> {
    let text =
        |(name, bytes): (String, Vec<u8>)| (name, String::from_utf8_lossy(&bytes).into_owned());
    unpacked(bytes).into_iter().map(text).collect()
}
