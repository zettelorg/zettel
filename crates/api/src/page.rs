//! Pages, and what can be done with one.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use time::OffsetDateTime;
use ts_rs::TS;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::body::left_out;
use crate::lists::{a_few, a_few_if_any};
use crate::newtypes::branded;
use crate::{
    AccessLevel, Icon, ListEnd, MarkdownLoss, NewPlace, OtherName, PageId, PageNode, PageTitle,
    PathStep, Person, ReadersChange, SaidPlace, SpaceId, Timestamp, WrongField,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PageState {
    Live,
    Trashed {
        at: Timestamp,
        /// `null` once that account is deleted.
        by: Option<Person>,
    },
}

/// Whether a page is in the trash, for whoever reads its text. [`PageState`] says since when, and by whom.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum LiveOrTrashed {
    Live,
    Trashed,
}

/// A page without its content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Page {
    pub node: PageNode,
    pub state: PageState,
    /// `null` once that account is deleted.
    pub created_by: Option<Person>,
    pub created_at: Timestamp,
    /// From the space down, without the page itself.
    pub path: Vec<PathStep>,
    /// Where a browser opens the page.
    pub url: String,
}

/// A page to make. Where it goes is said as in [`MovePage`](crate::MovePage): with `parent_page_id` or `space_id`, or with
/// `before_page_id` or `after_page_id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewPage {
    pub title: PageTitle,
    /// The page to put it in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub parent_page_id: Option<PageId>,
    /// The space to put it in, at the top.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub space_id: Option<SpaceId>,
    /// The page to put it directly before, in whatever that one is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub before_page_id: Option<PageId>,
    /// The page to put it directly after, in whatever that one is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub after_page_id: Option<PageId>,
    /// Where in the page or the space. Left out, it is `last`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub position: Option<ListEnd>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub icon: Option<Icon>,
    /// The text of the page, as Markdown. Left out, the page is empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false, max_length = 1_048_576)]
    #[ts(optional)]
    pub markdown: Option<String>,
}

/// A page to make, in the one place where it goes. See [`NewPage`], which is how a request says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageDraft {
    pub place: NewPlace,
    pub title: PageTitle,
    pub icon: Option<Icon>,
    pub markdown: Option<String>,
}

impl TryFrom<NewPage> for PageDraft {
    type Error = WrongField;

    fn try_from(said: NewPage) -> Result<Self, WrongField> {
        let NewPage {
            title,
            parent_page_id,
            space_id,
            before_page_id,
            after_page_id,
            position,
            icon,
            markdown,
        } = said;
        let place = SaidPlace {
            parent_page_id,
            space_id,
            before_page_id,
            after_page_id,
            position,
        };
        Ok(Self {
            place: place.read_one()?,
            title,
            icon,
            markdown,
        })
    }
}

impl From<PageDraft> for NewPage {
    fn from(draft: PageDraft) -> Self {
        let place = SaidPlace::from(draft.place);
        Self {
            title: draft.title,
            parent_page_id: place.parent_page_id,
            space_id: place.space_id,
            before_page_id: place.before_page_id,
            after_page_id: place.after_page_id,
            position: place.position,
            icon: draft.icon,
            markdown: draft.markdown,
        }
    }
}

/// A page that was made just now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct CreatedPage {
    pub node: PageNode,
    pub state: PageState,
    pub created_by: Option<Person>,
    pub created_at: Timestamp,
    /// From the space down, without the page itself.
    pub path: Vec<PathStep>,
    /// Where a browser opens the page.
    pub url: String,
    /// What the `markdown` said and a page cannot hold. Only there if the page was made with some.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub lost: Option<Vec<MarkdownLoss>>,
}

impl CreatedPage {
    #[must_use]
    pub fn new(page: Page, lost: Option<Vec<MarkdownLoss>>) -> Self {
        let Page {
            node,
            state,
            created_by,
            created_at,
            path,
            url,
        } = page;
        Self {
            node,
            state,
            created_by,
            created_at,
            path,
            url,
            lost,
        }
    }
}

/// A page in the place where it was just put.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct MovedPage {
    pub node: PageNode,
    pub state: PageState,
    pub created_by: Option<Person>,
    pub created_at: Timestamp,
    /// From the space down, without the page itself.
    pub path: Vec<PathStep>,
    /// Where a browser opens the page.
    pub url: String,
    /// Who reads the page now and who did before. Only there if the page takes its access from another place now. It
    /// says nothing about pages below that have lists of their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub readers: Option<ReadersChange>,
}

impl MovedPage {
    #[must_use]
    pub fn new(page: Page, readers: Option<ReadersChange>) -> Self {
        let Page {
            node,
            state,
            created_by,
            created_at,
            path,
            url,
        } = page;
        Self {
            node,
            state,
            created_by,
            created_at,
            path,
            url,
            readers,
        }
    }
}

/// One change to a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema, TS)]
#[serde(tag = "edit", rename_all = "snake_case")]
pub enum PageEdit {
    SetTitle {
        title: PageTitle,
        /// The titles that this may replace. If the page has another one by now, nothing is changed, and the
        /// answer is `title_changed`. Left out, the last change wins.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        expected: Option<KnownTitles>,
    },
    SetIcon {
        icon: Icon,
    },
    ClearIcon,
    /// Makes these, at most 10, all there are. The date of the last edit stays.
    SetOtherNames {
        names: Vec<OtherName>,
    },
}

impl PageEdit {
    pub const MAX_OTHER_NAMES: usize = 10;
}

fn some_names<'de, D: Deserializer<'de>>(json: D) -> Result<Option<Vec<OtherName>>, D::Error> {
    a_few_if_any(json, 0..=PageEdit::MAX_OTHER_NAMES, "other names")
}

/// At most 20 titles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(try_from = "Vec<PageTitle>", into = "Vec<PageTitle>")]
#[schema(max_items = 20)]
pub struct KnownTitles(Vec<PageTitle>);

/// Why a list is no [`KnownTitles`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("name at most {} titles", KnownTitles::MAX)]
pub struct KnownTitlesError;

impl KnownTitles {
    pub const MAX: usize = 20;

    #[must_use]
    pub fn as_slice(&self) -> &[PageTitle] {
        &self.0
    }
}

impl TryFrom<Vec<PageTitle>> for KnownTitles {
    type Error = KnownTitlesError;

    fn try_from(titles: Vec<PageTitle>) -> Result<Self, KnownTitlesError> {
        if titles.len() <= Self::MAX {
            Ok(Self(titles))
        } else {
            Err(KnownTitlesError)
        }
    }
}

impl From<KnownTitles> for Vec<PageTitle> {
    fn from(titles: KnownTitles) -> Self {
        titles.0
    }
}

/// Written out for the same reason as that of [`SpaceEdit`](crate::SpaceEdit): so that a value that is wrong
/// is named.
impl<'de> Deserialize<'de> for PageEdit {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "snake_case")]
        enum Edit {
            SetTitle,
            SetIcon,
            ClearIcon,
            SetOtherNames,
        }

        #[derive(Deserialize)]
        struct Fields {
            edit: Edit,
            title: Option<PageTitle>,
            expected: Option<KnownTitles>,
            icon: Option<Icon>,
            #[serde(default, deserialize_with = "some_names")]
            names: Option<Vec<OtherName>>,
        }

        let fields = Fields::deserialize(deserializer)?;
        let missing = D::Error::missing_field;
        Ok(match fields.edit {
            Edit::SetTitle => Self::SetTitle {
                title: fields.title.ok_or_else(|| missing("title"))?,
                expected: fields.expected,
            },
            Edit::SetIcon => Self::SetIcon {
                icon: fields.icon.ok_or_else(|| missing("icon"))?,
            },
            Edit::ClearIcon => Self::ClearIcon,
            Edit::SetOtherNames => Self::SetOtherNames {
                names: fields.names.ok_or_else(|| missing("names"))?,
            },
        })
    }
}

/// What happens to the pages below one that is duplicated: `none` leaves them out, `all` copies them too,
/// but for those with a restricted access list of their own.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum SubpageCopy {
    #[default]
    None,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct DuplicatePage {
    /// Left out, it is `none`.
    #[serde(default, deserialize_with = "left_out")]
    pub subpages: SubpageCopy,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct DuplicatedPage {
    pub page: Page,
    /// How many restricted subpages were left out. Counts only those the caller can see.
    pub skipped_restricted: u32,
}

/// What it takes to get a page out of the trash. `original`: it can go back to where it was. `choose`: the
/// page above it is in the trash or gone, so it needs a new place. `not_allowed`: the reader may not
/// change the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum RestorePlace {
    Original,
    Choose,
    NotAllowed,
}

/// A line of the trash. Pages that went there together with one above them are not listed, unless
/// the reader cannot see that one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct TrashedPage {
    pub id: PageId,
    pub title: PageTitle,
    pub icon: Option<Icon>,
    pub at: Timestamp,
    /// `null` once that account is deleted.
    pub by: Option<Person>,
    pub level: AccessLevel,
    pub restore: RestorePlace,
}

/// Up to 500 lines of the trash, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct TrashPart {
    pub pages: Vec<TrashedPage>,
    /// Where this part ends, to ask for the next one with; `null` on the last part.
    pub next: Option<TrashCursor>,
}

/// A place in the trash. Send back what `next` says. It holds the time as well as the page, so it still
/// works when that page has left the trash.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(try_from = "String", into = "String")]
#[schema(value_type = String, format = "trash-cursor")]
#[ts(as = "<Self as crate::newtypes::Branded>::Brand")]
pub struct TrashCursor((Timestamp, PageId));

impl TrashCursor {
    /// After the page `page_id`, which went to the trash at `at`.
    #[must_use]
    pub fn after(at: Timestamp, page_id: PageId) -> Self {
        Self((at, page_id))
    }

    #[must_use]
    pub fn at(self) -> Timestamp {
        self.0.0
    }

    #[must_use]
    pub fn page_id(self) -> PageId {
        self.0.1
    }
}

branded!(TrashCursor);

/// Why text is no [`TrashCursor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a place in the trash must be the `next` of a part of it")]
pub struct TrashCursorError;

impl From<TrashCursor> for String {
    /// The time in microseconds, which is all that Postgres stores, and the page.
    fn from(cursor: TrashCursor) -> Self {
        let micros = OffsetDateTime::from(cursor.at()).unix_timestamp_nanos() / 1000;
        format!("{micros}_{}", cursor.page_id().0)
    }
}

impl TryFrom<String> for TrashCursor {
    type Error = TrashCursorError;

    fn try_from(text: String) -> Result<Self, TrashCursorError> {
        let read = || {
            let (micros, page) = text.split_once('_')?;
            let nanos = i128::from(micros.parse::<i64>().ok()?) * 1000;
            let at = OffsetDateTime::from_unix_timestamp_nanos(nanos).ok()?;
            Some(Self::after(at.into(), PageId(Uuid::try_parse(page).ok()?)))
        };
        // One place is written in one way.
        read()
            .filter(|cursor| String::from(*cursor) == text)
            .ok_or(TrashCursorError)
    }
}

/// Pages to put in the trash together: all of them, or none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct TrashPages {
    /// 1 to 100. One that is below another one of them goes along with that, and comes back with it.
    #[serde(deserialize_with = "some_pages")]
    pub page_ids: Vec<PageId>,
}

impl TrashPages {
    /// How many pages one request names.
    pub const MAX_PAGES: usize = 100;
}

fn some_pages<'de, D: Deserializer<'de>>(json: D) -> Result<Vec<PageId>, D::Error> {
    a_few(json, 1..=TrashPages::MAX_PAGES, "pages at a time")
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    NewPage::export_all(config)?;
    CreatedPage::export_all(config)?;
    PageEdit::export_all(config)?;
    MovedPage::export_all(config)?;
    DuplicatePage::export_all(config)?;
    DuplicatedPage::export_all(config)?;
    TrashPart::export_all(config)?;
    TrashPages::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn every_edit_is_read_as_it_is_written_and_needs_what_belongs_to_it() {
        let title = PageTitle::try_from("Fish".to_owned()).unwrap();
        let icon = Icon::try_from("\u{1f41f}".to_owned()).unwrap();
        let expected = None;
        let names = vec![OtherName::try_from("Pisces".to_owned()).unwrap()];
        for (edit, belongs) in [
            (PageEdit::SetTitle { title, expected }, Some("title")),
            (PageEdit::SetIcon { icon }, Some("icon")),
            (PageEdit::ClearIcon, None),
            (PageEdit::SetOtherNames { names }, Some("names")),
        ] {
            let mut written = serde_json::to_value(&edit).unwrap();
            let read: PageEdit = serde_json::from_value(written.clone()).unwrap();
            assert_eq!(read, edit);
            let fields = written.as_object_mut().unwrap();
            assert_eq!(fields.len(), 1 + usize::from(belongs.is_some()));
            let Some(field) = belongs else {
                continue;
            };
            fields.remove(field).unwrap();
            let missing = serde_json::from_value::<PageEdit>(written).unwrap_err();
            assert_eq!(missing.to_string(), format!("missing field `{field}`"));
        }
        for not_an_edit in [json!({}), json!({ "edit": "delete" }), json!("clear_icon")] {
            assert!(serde_json::from_value::<PageEdit>(not_an_edit).is_err());
        }
    }

    /// The type trims them, so they are compared in the form in which titles are stored.
    #[test]
    fn a_change_of_a_title_may_name_up_to_twenty_titles() {
        let read = |expected| {
            let edit = json!({ "edit": "set_title", "title": "New", "expected": expected });
            serde_json::from_value::<PageEdit>(edit)
        };
        let PageEdit::SetTitle { expected, .. } = read(json!([" Fish ", ""])).unwrap() else {
            panic!("it is a title");
        };
        let expected = expected.unwrap();
        let known: Vec<&str> = expected.as_slice().iter().map(PageTitle::as_str).collect();
        assert_eq!(known, ["Fish", ""]);
        for (count, is_fine) in [(0, true), (20, true), (21, false)] {
            assert_eq!(read(json!(vec!["x"; count])).is_ok(), is_fine, "{count}");
        }
        // As if it were left out.
        assert!(read(json!(null)).is_ok());
        for bad in [json!("x"), json!(["a\nb"])] {
            assert!(read(bad.clone()).is_err(), "{bad}");
        }
        // Whoever does not say it sends what was sent before there was this field.
        let without = json!({ "edit": "set_title", "title": "New" });
        let edit: PageEdit = serde_json::from_value(without.clone()).unwrap();
        assert_eq!(serde_json::to_value(edit).unwrap(), without);
    }

    /// Many programs send every field that any edit has.
    #[test]
    fn what_another_edit_has_may_be_null() {
        let edit = json!({ "edit": "clear_icon", "title": null, "expected": null, "icon": null, "names": null });
        let edit: PageEdit = serde_json::from_value(edit).unwrap();
        assert_eq!(edit, PageEdit::ClearIcon);
        let none = json!({ "edit": "set_other_names", "names": null });
        assert!(serde_json::from_value::<PageEdit>(none).is_err());
    }

    #[test]
    fn a_page_has_a_bounded_number_of_other_names() {
        for (count, is_fine) in [(0, true), (10, true), (11, false)] {
            let edit = json!({ "edit": "set_other_names", "names": vec!["Fish"; count] });
            let read = serde_json::from_value::<PageEdit>(edit);
            assert_eq!(read.is_ok(), is_fine, "{count}: {read:?}");
        }
    }

    #[test]
    fn a_place_in_the_trash_is_read_as_it_is_written() {
        let page = "0190a0f5-7c1e-7b52-8a43-1f0e6b9d2c11";
        let place = |text: &str| serde_json::from_value::<TrashCursor>(json!(text));
        let text = format!("1766674800500001_{page}");
        let read = place(&text).unwrap();
        let at = serde_json::to_value(read.at()).unwrap();
        assert_eq!(at, json!("2025-12-25T15:00:00.500001Z"));
        assert_eq!(read.page_id().0.to_string(), page);
        assert_eq!(serde_json::to_value(read).unwrap(), json!(text));
        for bad in [
            "",
            page,
            &format!("_{page}"),
            &format!("+1_{page}"),
            &format!("9223372036854775807_{page}"),
            &format!("99999999999999999999_{page}"),
            &format!("1_{}", page.to_uppercase()),
            "1_2",
        ] {
            assert!(place(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn one_to_a_hundred_pages_go_to_the_trash_together() {
        let read = |count| {
            let page_ids = vec![PageId::generate(); count];
            serde_json::from_value::<TrashPages>(json!({ "page_ids": page_ids }))
        };
        for (count, is_fine) in [(0, false), (1, true), (100, true), (101, false)] {
            assert_eq!(read(count).is_ok(), is_fine, "{count}");
        }
    }
}
