//! One page in an archive of its own, for tests that measure what an export takes.

use time::OffsetDateTime;
use zettel_api::{
    AboutPage, AccessLevel, Block, ExportFormat, Page, PageId, PageKind, PageNode, PageState,
    PageTitle, PlaceNow, Placement, Timestamp, WorkspaceId, WorkspaceName, with_place,
};
use zettel_doc::markdown::Names;
use zettel_export::{
    Archive, Exported, Head, Leaf, PageContent, PageData, Plan, Threads, WorkspaceRecord,
};

/// Writes a page with these blocks, as an export does when its turn comes. What was made of it is in the archive.
pub(crate) fn exported(blocks: Vec<Block>, format: ExportFormat) -> Archive {
    let id = PageId::generate();
    let title = PageTitle::try_from("A page".to_owned()).unwrap();
    let exported = Exported::Page { page_id: id };
    let leaf = Leaf {
        id,
        space: None,
        above: None,
        position: None,
        title: title.clone(),
    };
    let plan = Plan::new(exported, format, &[], vec![leaf]);
    let now: Timestamp = OffsetDateTime::UNIX_EPOCH.into();
    let head = Head {
        exported,
        workspace: WorkspaceRecord {
            id: WorkspaceId::generate(),
            name: WorkspaceName::try_from("Family".to_owned()).unwrap(),
        },
        spaces: Vec::new(),
        exported_at: now,
        app_version: String::new(),
    };
    let place = PlaceNow::new(Placement::Root, None);
    let node = with_place!(place; PageNode {
        id,
        title,
        kind: PageKind::Page,
        sort_key: None,
        other_names: Vec::new(),
        icon: None,
        level: AccessLevel::View,
        updated_at: now,
        edited_by: None,
        is_public: false,
    });
    let data = PageData {
        properties: Vec::new(),
        database: None,
        filter_tags: Vec::new(),
        page: Page::new(
            node,
            AboutPage {
                state: PageState::Live,
                created_by: None,
                created_at: now,
                path: Vec::new(),
                url: String::new(),
            },
        ),
        tags: Vec::new(),
        files: Vec::new(),
        content: PageContent::Whole { blocks },
        names: Names::default(),
        threads: Threads::None,
    };
    let mut archive = Archive::new(plan, head);
    let (place, _) = archive.plan().at(0).unwrap();
    archive.page(place, data).unwrap();
    archive
}
