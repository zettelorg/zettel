//! What a page is called, and its icon: one change to any of it, and what was there before.
//!
//! [`ChangePage`] is what a request says. [`PageEdit`] is what the database does, and only the `TryFrom` here and the
//! constructors make one: it always changes something.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::lists::a_few_if_any;
use crate::{
    Icon, OtherName, Page, PageNode, PageState, PageTitle, PathStep, Person, Timestamp, WrongField,
};

/// The icon that something has or is to have: an emoji, or `""` for none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(try_from = "String", into = "String")]
#[schema(value_type = String, max_length = 16, format = "emoji")]
#[ts(type = "string")]
pub struct IconOrNone(Option<Icon>);

impl IconOrNone {
    /// Takes the icon away.
    pub const NONE: Self = Self(None);

    #[must_use]
    pub fn icon(&self) -> Option<&Icon> {
        self.0.as_ref()
    }

    /// The emoji, or `""`.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.icon().map_or("", Icon::as_str)
    }
}

impl From<Option<Icon>> for IconOrNone {
    fn from(icon: Option<Icon>) -> Self {
        Self(icon)
    }
}

impl TryFrom<String> for IconOrNone {
    type Error = <Icon as TryFrom<String>>::Error;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let icon = (!text.is_empty()).then(|| Icon::try_from(text));
        icon.transpose().map(Self)
    }
}

impl From<IconOrNone> for String {
    fn from(icon: IconOrNone) -> Self {
        icon.0.map(Self::from).unwrap_or_default()
    }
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

/// What a page is to be called from now on, and its icon. Say one of `title`, `icon` and `other_names`, or several:
/// all of them are changed, or none is. What is left out stays.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, TS)]
pub struct ChangePage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub title: Option<PageTitle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub icon: Option<IconOrNone>,
    /// All the other names there are to be, at most 10. `[]` takes them away.
    #[serde(
        default,
        deserialize_with = "some_names",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false, max_items = 10)]
    #[ts(optional)]
    pub other_names: Option<Vec<OtherName>>,
    /// The titles that `title` may replace. If the page has another one by now, nothing is changed, and the answer is
    /// `title_changed`. Left out, the last change wins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub expected_titles: Option<KnownTitles>,
    /// What a new title was sent as up to 0.2: `set_title`, with `title` and `expected`. A tab of the web app that was
    /// open when the server was updated still does. It goes with 0.4, and `expected` as well.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false, deprecated)]
    #[ts(skip)]
    pub edit: Option<String>,
    /// What `expected_titles` was called then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false, deprecated)]
    #[ts(skip)]
    pub expected: Option<Vec<PageTitle>>,
}

fn some_names<'de, D: Deserializer<'de>>(json: D) -> Result<Option<Vec<OtherName>>, D::Error> {
    a_few_if_any(json, 0..=PageEdit::MAX_OTHER_NAMES, "other names")
}

/// A new title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleEdit {
    pub title: PageTitle,
    /// The titles that it may replace. `None`: whichever is there.
    pub expected: Option<KnownTitles>,
}

/// One change to what a page is called and to its icon, of one of them at least. `None` leaves something as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageEdit {
    title: Option<TitleEdit>,
    icon: Option<IconOrNone>,
    other_names: Option<Vec<OtherName>>,
}

impl PageEdit {
    pub const MAX_OTHER_NAMES: usize = 10;

    const NOTHING: Self = Self {
        title: None,
        icon: None,
        other_names: None,
    };

    #[must_use]
    pub fn of_title(title: PageTitle, expected: Option<KnownTitles>) -> Self {
        Self {
            title: Some(TitleEdit { title, expected }),
            ..Self::NOTHING
        }
    }

    #[must_use]
    pub fn of_icon(icon: IconOrNone) -> Self {
        Self {
            icon: Some(icon),
            ..Self::NOTHING
        }
    }

    #[must_use]
    pub fn of_other_names(names: Vec<OtherName>) -> Self {
        Self {
            other_names: Some(names),
            ..Self::NOTHING
        }
    }

    #[must_use]
    pub fn title(&self) -> Option<&TitleEdit> {
        self.title.as_ref()
    }

    #[must_use]
    pub fn icon(&self) -> Option<&IconOrNone> {
        self.icon.as_ref()
    }

    #[must_use]
    pub fn other_names(&self) -> Option<&[OtherName]> {
        self.other_names.as_deref()
    }
}

/// The word of a new title in a request from before.
const SET_TITLE: &str = "set_title";

/// The titles that a new one may replace, in the words of today or in those of before.
fn known_titles(
    edit: Option<&str>,
    expected: Option<Vec<PageTitle>>,
    expected_titles: Option<KnownTitles>,
) -> Result<Option<KnownTitles>, WrongField> {
    match (edit, expected, expected_titles) {
        (Some(word), _, _) if word != SET_TITLE => Err(WrongField {
            field: "edit",
            message: "leave out `edit`, and say what the page is to have as `title`, `icon` or `other_names`: an \
                      `icon` of `\"\"` takes it away",
        }),
        (_, Some(_), Some(_)) => Err(WrongField {
            field: "expected",
            message: "leave out `expected`: `expected_titles` says the same",
        }),
        (None, Some(_), None) => Err(WrongField {
            field: "expected",
            message: "say `expected_titles` for the titles that the new one may replace",
        }),
        (Some(_), Some(titles), None) => {
            let titles = KnownTitles::try_from(titles);
            titles.map(Some).map_err(|KnownTitlesError| WrongField {
                field: "expected",
                message: "name at most 20 titles",
            })
        }
        (_, None, titles) => Ok(titles),
    }
}

impl TryFrom<ChangePage> for PageEdit {
    type Error = WrongField;

    fn try_from(said: ChangePage) -> Result<Self, WrongField> {
        let ChangePage {
            title,
            icon,
            other_names,
            expected_titles,
            edit,
            expected,
        } = said;
        let title = match (
            title,
            known_titles(edit.as_deref(), expected, expected_titles)?,
        ) {
            (Some(title), expected) => Some(TitleEdit { title, expected }),
            (None, None) => None,
            (None, Some(_)) => {
                return Err(WrongField {
                    field: "expected_titles",
                    message: "`expected_titles` are those that a new `title` may replace: say that as well, or leave \
                              them out",
                });
            }
        };
        let edit = Self {
            title,
            icon,
            other_names,
        };
        if edit == Self::NOTHING {
            return Err(WrongField {
                field: "title",
                message: "say what to change, with one or more of `title`, `icon` and `other_names`",
            });
        }
        Ok(edit)
    }
}

/// How a program of ours says it.
impl From<PageEdit> for ChangePage {
    fn from(edit: PageEdit) -> Self {
        let PageEdit {
            title,
            icon,
            other_names,
        } = edit;
        let (title, expected_titles) = match title {
            Some(TitleEdit { title, expected }) => (Some(title), expected),
            None => (None, None),
        };
        Self {
            title,
            icon,
            other_names,
            expected_titles,
            edit: None,
            expected: None,
        }
    }
}

/// What a page was called and its icon, before a change: only what the change made another one. It is in the words in
/// which a change says it, so sent back as it is it undoes that change.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, TS)]
pub struct PageWas {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub title: Option<PageTitle>,
    /// `""` if it had none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub icon: Option<IconOrNone>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub other_names: Option<Vec<OtherName>>,
}

impl PageWas {
    /// The same, or `None` if it says nothing.
    #[must_use]
    pub fn if_any(self) -> Option<Self> {
        (self != Self::default()).then_some(self)
    }
}

/// A page with its new title, icon or other names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ChangedPage {
    pub node: PageNode,
    pub state: PageState,
    /// `null` once that account is deleted.
    pub created_by: Option<Person>,
    pub created_at: Timestamp,
    /// From the space down, without the page itself.
    pub path: Vec<PathStep>,
    /// Where a browser opens the page.
    pub url: String,
    /// What was there before. Send it as a change to undo this one. Only there if something is another one now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub was: Option<PageWas>,
}

impl ChangedPage {
    #[must_use]
    pub fn new(page: Page, was: PageWas) -> Self {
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
            was: was.if_any(),
        }
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    ChangePage::export_all(config)?;
    ChangedPage::export_all(config)
}

#[cfg(test)]
#[path = "page_edit_tests.rs"]
mod tests;
