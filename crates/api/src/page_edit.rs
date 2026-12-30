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

impl From<PageTitle> for KnownTitles {
    fn from(title: PageTitle) -> Self {
        Self(vec![title])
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
/// all of them are changed, or none is. What is left out stays. `expected_titles`, `expected_icon` and
/// `expected_other_names` say what may be replaced, each beside the one that it is about. Left out, the last change wins.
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
    /// `title_changed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub expected_titles: Option<KnownTitles>,
    /// The icon that `icon` may replace, `""` for none. If the page has another one by now: `value_changed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub expected_icon: Option<IconOrNone>,
    /// The other names that `other_names` may replace, all of them in their order. If the page has others by now:
    /// `value_changed`.
    #[serde(
        default,
        deserialize_with = "some_names",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false, max_items = 10)]
    #[ts(optional)]
    pub expected_other_names: Option<Vec<OtherName>>,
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

/// Something new for a page, in the place of what it has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replacement<T, Known = T> {
    pub new: T,
    /// What it may replace. `None`: whatever is there.
    pub expected: Option<Known>,
}

impl<T, Known> Replacement<T, Known> {
    /// `None` if nothing was said. `alone` is for somebody who has only said what may be replaced.
    fn read(
        new: Option<T>,
        expected: Option<Known>,
        alone: WrongField,
    ) -> Result<Option<Self>, WrongField> {
        match (new, expected) {
            (Some(new), expected) => Ok(Some(Self { new, expected })),
            (None, None) => Ok(None),
            (None, Some(_)) => Err(alone),
        }
    }
}

/// How a program of ours says it: what is new, and what it may replace.
fn said<T, Known>(change: Option<Replacement<T, Known>>) -> (Option<T>, Option<Known>) {
    change.map_or((None, None), |Replacement { new, expected }| {
        (Some(new), expected)
    })
}

/// One change to what a page is called and to its icon, of one of them at least. `None` leaves something as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageEdit {
    title: Option<Replacement<PageTitle, KnownTitles>>,
    icon: Option<Replacement<IconOrNone>>,
    other_names: Option<Replacement<Vec<OtherName>>>,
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
            title: Some(Replacement {
                new: title,
                expected,
            }),
            ..Self::NOTHING
        }
    }

    /// Whatever is there.
    #[must_use]
    pub fn of_icon(icon: IconOrNone) -> Self {
        Self {
            icon: Some(Replacement {
                new: icon,
                expected: None,
            }),
            ..Self::NOTHING
        }
    }

    /// Whatever is there.
    #[must_use]
    pub fn of_other_names(names: Vec<OtherName>) -> Self {
        Self {
            other_names: Some(Replacement {
                new: names,
                expected: None,
            }),
            ..Self::NOTHING
        }
    }

    #[must_use]
    pub fn title(&self) -> Option<&Replacement<PageTitle, KnownTitles>> {
        self.title.as_ref()
    }

    #[must_use]
    pub fn icon(&self) -> Option<&Replacement<IconOrNone>> {
        self.icon.as_ref()
    }

    #[must_use]
    pub fn other_names(&self) -> Option<&Replacement<Vec<OtherName>>> {
        self.other_names.as_ref()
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

const ONLY_EXPECTED_TITLES: WrongField = WrongField {
    field: "expected_titles",
    message: "`expected_titles` are those that a new `title` may replace: say that as well, or leave them out",
};

const ONLY_EXPECTED_ICON: WrongField = WrongField {
    field: "expected_icon",
    message: "`expected_icon` is the one that a new `icon` may replace: say that as well, or leave it out",
};

const ONLY_EXPECTED_NAMES: WrongField = WrongField {
    field: "expected_other_names",
    message: "`expected_other_names` are those that new `other_names` may replace: say these as well, or leave them out",
};

impl TryFrom<ChangePage> for PageEdit {
    type Error = WrongField;

    fn try_from(said: ChangePage) -> Result<Self, WrongField> {
        let ChangePage {
            title,
            icon,
            other_names,
            expected_titles,
            expected_icon,
            expected_other_names,
            edit,
            expected,
        } = said;
        let expected_titles = known_titles(edit.as_deref(), expected, expected_titles)?;
        let edit = Self {
            title: Replacement::read(title, expected_titles, ONLY_EXPECTED_TITLES)?,
            icon: Replacement::read(icon, expected_icon, ONLY_EXPECTED_ICON)?,
            other_names: Replacement::read(other_names, expected_other_names, ONLY_EXPECTED_NAMES)?,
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
        let (title, expected_titles) = said(title);
        let (icon, expected_icon) = said(icon);
        let (other_names, expected_other_names) = said(other_names);
        Self {
            title,
            icon,
            other_names,
            expected_titles,
            expected_icon,
            expected_other_names,
            edit: None,
            expected: None,
        }
    }
}

/// Something of a page that a change made another one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Swap<T> {
    was: T,
    became: T,
}

impl<T: PartialEq> Swap<T> {
    /// `None` if both are the same: then nothing was changed.
    #[must_use]
    pub fn between(was: T, became: T) -> Option<Self> {
        (was != became).then_some(Self { was, became })
    }
}

impl<T> Swap<T> {
    #[must_use]
    pub fn was(&self) -> &T {
        &self.was
    }

    #[must_use]
    pub fn became(&self) -> &T {
        &self.became
    }
}

/// What a change made of a page: only what is another one since then.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PageSwap {
    pub title: Option<Swap<PageTitle>>,
    pub icon: Option<Swap<IconOrNone>>,
    pub other_names: Option<Swap<Vec<OtherName>>>,
}

/// What a page was called and its icon, before a change: only what the change made another one. Beside each is what the
/// change made of it, as what may be replaced. So sent back as it is, it undoes that change, and is refused if somebody
/// has made something else of it since.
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
    /// The title that the change gave it. There is just one, beside `title`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub expected_titles: Option<KnownTitles>,
    /// The icon that the change gave it, beside `icon`. `""` if it took the icon away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub expected_icon: Option<IconOrNone>,
    /// The other names that the change gave it, beside `other_names`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub expected_other_names: Option<Vec<OtherName>>,
}

impl PageWas {
    /// `None` if nothing is another one.
    #[must_use]
    pub fn of(swap: PageSwap) -> Option<Self> {
        fn parts<T>(swap: Option<Swap<T>>) -> (Option<T>, Option<T>) {
            swap.map_or((None, None), |Swap { was, became }| {
                (Some(was), Some(became))
            })
        }
        if swap == PageSwap::default() {
            return None;
        }
        let PageSwap {
            title,
            icon,
            other_names,
        } = swap;
        let (title, new_title) = parts(title);
        let (icon, expected_icon) = parts(icon);
        let (other_names, expected_other_names) = parts(other_names);
        Some(Self {
            title,
            icon,
            other_names,
            expected_titles: new_title.map(KnownTitles::from),
            expected_icon,
            expected_other_names,
        })
    }
}

/// How a program sends it back.
impl From<PageWas> for ChangePage {
    fn from(was: PageWas) -> Self {
        let PageWas {
            title,
            icon,
            other_names,
            expected_titles,
            expected_icon,
            expected_other_names,
        } = was;
        Self {
            title,
            icon,
            other_names,
            expected_titles,
            expected_icon,
            expected_other_names,
            edit: None,
            expected: None,
        }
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
    /// What was there before. Send it as a change to undo this one, for as long as nobody has made another change to the
    /// same. Only there if something is another one now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub was: Option<PageWas>,
}

impl ChangedPage {
    #[must_use]
    pub fn new(page: Page, was: Option<PageWas>) -> Self {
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
            was,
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
