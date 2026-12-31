//! What the server says on a workspace's event socket, as JSON text frames.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::PageId;

/// Something changed in a workspace. An event names pages by id at most: never a title, a name or an
/// access list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WorkspaceEvent {
    /// The server listens for this client now: load what is on the screen.
    Ready,
    /// Something was missed: fetch everything again.
    Resync,
    /// These pages, at most 100, changed: fetch them again.
    PagesChanged {
        page_ids: Vec<PageId>,
    },
    /// These pages, at most 100, are gone for the reader: drop them now.
    PagesRemoved {
        page_ids: Vec<PageId>,
    },
    /// More than 100 pages changed at once: fetch the tree again.
    TreeChanged,
    /// What the reader may see changed: fetch the tree, the tags and the open pages again.
    AccessChanged,
    SpacesChanged,
    MembersChanged,
    WorkspaceChanged,
    FavoritesChanged,
    /// What the reader was told in this workspace is different: ask for the count again, and for the list if it
    /// is open. It says nothing else, and no page. It is not sent when a page goes, comes back, or is closed or
    /// opened to the reader, which changes the count and the list as well: ask again on `pages_changed`,
    /// `pages_removed`, `tree_changed` and `access_changed` too.
    InboxChanged,
    /// A tag that the reader knows of was made, changed or deleted. A deleted one is on no page any more, and no
    /// page is named for that. A page that somebody puts a tag on or takes it off is in `pages_changed`.
    TagsChanged,
    /// What these pages, at most 100, have of their properties changed: ask for it again. Of their nodes only the date of the
    /// last edit and who made it are other ones.
    ValuesChanged {
        page_ids: Vec<PageId>,
    },
    /// A property, an option, or a column or view of a database that the reader may know of was made, changed
    /// or deleted, or more than 100 values at once.
    PropertiesChanged {
        /// The databases that show it, of those that the reader can open: whoever has one of them on the screen asks for it again.
        /// None for a property that no database shows. `null` if it can be any of them, or a page that is no row.
        database_ids: Option<Vec<PageId>>,
    },
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    WorkspaceEvent::export_all(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether a page is public, what it is called and who may read it: all of that is asked for by whoever was
    /// told, with their own rights, and is in no event.
    #[test]
    fn no_event_says_more_of_a_page_than_its_id() {
        let schema = <WorkspaceEvent as utoipa::PartialSchema>::schema();
        let schema = serde_json::to_value(schema).unwrap();
        let kinds = schema["oneOf"].as_array().unwrap();
        assert!(kinds.len() > 10, "{} kinds of event", kinds.len());
        for kind in kinds {
            for (name, said) in kind["properties"].as_object().unwrap() {
                match name.as_str() {
                    "type" => {}
                    "page_ids" | "database_ids" => {
                        assert_eq!(said["items"]["$ref"], "#/components/schemas/PageId");
                    }
                    other => panic!("an event says `{other}`"),
                }
            }
        }
    }

    #[test]
    fn an_event_names_its_type_next_to_its_pages() {
        let page = PageId::generate();
        let changed = WorkspaceEvent::PagesChanged {
            page_ids: vec![page],
        };
        for (event, json) in [
            (
                changed,
                serde_json::json!({ "type": "pages_changed", "page_ids": [page] }),
            ),
            (
                WorkspaceEvent::Ready,
                serde_json::json!({ "type": "ready" }),
            ),
        ] {
            assert_eq!(serde_json::to_value(&event).unwrap(), json);
            assert_eq!(
                serde_json::from_value::<WorkspaceEvent>(json).unwrap(),
                event
            );
        }
    }
}
