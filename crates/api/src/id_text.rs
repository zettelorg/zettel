//! How an id may be written in a request. Every program that reads one asks here: the types on the wire, the tools for a
//! model, and `ztl`. The server writes each id in one form alone, with hyphens and in small letters.

use serde::de::{Deserialize as _, Deserializer, Error as _};
use uuid::Uuid;
use uuid::fmt::{Hyphenated, Simple};

/// The format that the document gives every id. It is not `uuid`: a program that holds what it sends to that one would
/// refuse the other forms.
pub const ID_FORMAT: &str = "id";

/// The type of the one thing that has an address for people.
const PAGE: &str = "PageId";

/// What may stand for the id of a thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdText {
    /// Its id.
    Id,
    /// Its id, or the address at which the app shows it.
    IdOrAddress,
}

impl IdText {
    /// For ids of the type that the document calls `name`.
    #[must_use]
    pub fn of(name: &str) -> Self {
        if name == PAGE {
            Self::IdOrAddress
        } else {
            Self::Id
        }
    }

    /// The id that `text` says: a UUID in either case, with hyphens or without. The `uuid` crate alone would also take one
    /// in braces, and one with `urn:uuid:` before it.
    #[must_use]
    pub fn read(self, text: &str) -> Option<Uuid> {
        let id = match text.len() {
            Hyphenated::LENGTH | Simple::LENGTH => Uuid::try_parse(text).ok(),
            _ => None,
        };
        match self {
            Self::Id => id,
            Self::IdOrAddress => id.or_else(|| shown_at(text)),
        }
    }

    /// What to say to somebody whose text is none.
    #[must_use]
    pub fn wanted(self) -> &'static str {
        match self {
            Self::Id => "an id looks like 0192f3a4-5b6c-7d8e-9f00-112233445566",
            Self::IdOrAddress => {
                "a page is named by its id, such as 0192f3a4-5b6c-7d8e-9f00-112233445566, or by the address that it has \
                 in the app"
            }
        }
    }
}

/// The page that the app shows at `address`: `https://notes.example.org/w/family/p/soup-0192f3a45b6c7d8e9f00112233445566`,
/// also without the server, and with whatever a browser adds to it. Its end alone says which page it is, as in the app
/// (`web/src/api/page-ref.ts`).
///
/// Whose server it is, nobody looks at. A page of another one is mostly a page that is not there. But a server that was
/// made from a backup of this one has pages with the same ids, and an address of one there leads to the one here.
fn shown_at(address: &str) -> Option<Uuid> {
    let address = address.split(['?', '#']).next()?;
    let (before, page) = address.trim_end_matches('/').rsplit_once("/p/")?;
    let (server, workspace) = before.rsplit_once("/w/")?;
    let is_server = server.is_empty()
        || ["https://", "http://"]
            .iter()
            .any(|scheme| server.starts_with(scheme));
    if !is_server || workspace.is_empty() || workspace.contains('/') || page.contains('/') {
        return None;
    }
    let (title, id) = page.split_at_checked(page.len().checked_sub(Simple::LENGTH)?)?;
    let is_apart = title.is_empty() || title.ends_with('-');
    is_apart.then(|| Uuid::try_parse(id).ok()).flatten()
}

/// Whether `text` is an id in the one form that is stored: with hyphens. Whatever reads what is stored in a page asks this
/// first, because the other programs that read it there, the browser above all (`parseId`), take that form alone.
#[must_use]
pub fn is_stored_id(text: &str) -> bool {
    text.len() == Hyphenated::LENGTH && Uuid::try_parse(text).is_ok()
}

/// Reads an id of the type `name`.
pub(crate) fn read<'de, D: Deserializer<'de>>(name: &str, json: D) -> Result<Uuid, D::Error> {
    let text = String::deserialize(json)?;
    let how = IdText::of(name);
    how.read(&text)
        .ok_or_else(|| D::Error::custom(how.wanted()))
}

#[cfg(test)]
mod tests {
    use utoipa::{PartialSchema as _, ToSchema as _};

    use super::*;
    use crate::{PageId, SpaceId};

    const ID: &str = "0190b2f0-7c3a-7e4b-9a51-0242ac120002";

    fn page(text: &str) -> Option<String> {
        let id: Option<PageId> = serde_json::from_value(text.into()).ok();
        id.map(|id| id.0.to_string())
    }

    /// Whatever it came as, it leaves in one form.
    #[test]
    fn an_id_is_read_with_hyphens_and_without() {
        for text in [
            ID.to_owned(),
            ID.to_uppercase(),
            ID.replace('-', ""),
            ID.replace('-', "").to_uppercase(),
        ] {
            let id: SpaceId = serde_json::from_value(text.clone().into()).unwrap();
            assert_eq!(serde_json::to_value(id).unwrap(), ID, "{text}");
            assert_eq!(page(&text).as_deref(), Some(ID), "{text}");
            assert_eq!(is_stored_id(&text), text.contains('-'), "{text}");
        }
        for bad in [
            String::new(),
            "42".to_owned(),
            "../../etc".to_owned(),
            format!("{ID}0"),
            format!(" {ID}"),
            format!("{{{ID}}}"),
            format!("urn:uuid:{ID}"),
            ID.replacen('-', "", 1),
            "é90b2f0-7c3a-7e4b-9a51-0242ac120002".to_owned(),
            "é90b2f07c3a7e4b9a510242ac12000".to_owned(),
        ] {
            assert_eq!(IdText::Id.read(&bad), None, "{bad}");
            assert!(!is_stored_id(&bad), "{bad}");
            assert_eq!(page(&bad), None, "{bad}");
        }
        assert!(serde_json::from_str::<PageId>("42").is_err());
    }

    #[test]
    fn a_page_is_also_named_by_its_address() {
        let end = ID.replace('-', "");
        for address in [
            format!("https://notes.example.org/w/family/p/{end}"),
            format!("https://notes.example.org/w/family/p/warm-soup-{end}"),
            format!("http://localhost:5173/w/family/p/caf%C3%A9-{end}?comment=x#y"),
            format!("https://notes.example.org/w/family/p/café-{end}/"),
            format!("/w/family/p/{end}"),
        ] {
            assert_eq!(page(&address).as_deref(), Some(ID), "{address}");
            assert!(!is_stored_id(&address), "{address}");
            let space: Result<SpaceId, _> = serde_json::from_value(address.into());
            assert!(space.is_err(), "nothing else has an address");
        }
        for elsewhere in [
            format!("https://notes.example.org/w/family/p/x{end}"),
            format!("https://notes.example.org/w/family/p/{ID}"),
            format!("https://notes.example.org/w/family/{end}"),
            format!("https://notes.example.org/w//p/{end}"),
            format!("https://notes.example.org/w/family/p/{end}/files"),
            format!("https://notes.example.org/shared/x/{end}"),
            format!("notes.example.org/w/family/p/{end}"),
            format!("javascript:/w/family/p/{end}"),
            "https://notes.example.org/w/family/p/soup".to_owned(),
        ] {
            assert_eq!(page(&elsewhere), None, "{elsewhere}");
        }
    }

    #[test]
    fn the_document_calls_an_id_what_programs_look_for() {
        let schema = serde_json::to_value(PageId::schema()).unwrap();
        assert_eq!(schema["format"], ID_FORMAT);
        assert_eq!(PageId::name(), PAGE);
    }
}
