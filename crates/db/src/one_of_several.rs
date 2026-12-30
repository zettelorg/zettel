//! A refusal about one of several things that a request names, so that whoever sent them knows which one it is.

use std::fmt;

use zettel_api::{PageId, TagName};

use crate::{DbError, Refusal};

/// The one that a refusal is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Named {
    /// One of `page_ids`.
    Page(PageId),
    /// One of the names of tags in `field`.
    Tag { name: TagName, field: &'static str },
}

impl Named {
    /// The field of the request that has the list.
    #[must_use]
    pub fn field(&self) -> &'static str {
        match self {
            Self::Page(_) => "page_ids",
            Self::Tag { field, .. } => field,
        }
    }
}

/// As a request says it. Whoever reads that has sent it.
impl fmt::Display for Named {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Page(page) => write!(f, "page {}", page.0),
            Self::Tag { name, .. } => write!(f, "tag \"{}\"", name.as_str()),
        }
    }
}

impl Refusal {
    /// The same about one of several.
    pub(crate) fn about(self, named: Named) -> DbError {
        DbError::RefusedOne {
            refusal: self,
            named,
        }
    }
}

impl DbError {
    /// The same, and if it is a refusal, about one of several pages.
    pub(crate) fn about_page(self, page: PageId) -> Self {
        match self {
            Self::Refused(refusal) => refusal.about(Named::Page(page)),
            other @ (Self::RefusedOne { .. }
            | Self::Unavailable(_)
            | Self::OutcomeUnknown(_)
            | Self::Constraint { .. }
            | Self::Internal(_)) => other,
        }
    }

    /// The same for a request that names one thing alone, by its address: that needs no telling which one it is.
    pub(crate) fn about_the_only_one(self) -> Self {
        match self {
            Self::RefusedOne { refusal, .. } => Self::Refused(refusal),
            other @ (Self::Refused(_)
            | Self::Unavailable(_)
            | Self::OutcomeUnknown(_)
            | Self::Constraint { .. }
            | Self::Internal(_)) => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_names_the_one_that_it_is_about_and_only_of_several() {
        let page = PageId::generate();
        let one = DbError::from(Refusal::PAGE_TRASHED).about_page(page);
        let words = format!("page {}: this page is in the trash", page.0);
        assert_eq!(one.to_string(), words);
        // Whoever has said already which one it is knows better.
        let again = one.about_page(PageId::generate());
        assert_eq!(again.to_string(), words);
        let alone = again.about_the_only_one();
        assert_eq!(alone.to_string(), Refusal::PAGE_TRASHED.message);
        let name = TagName::try_from("Garden".to_owned()).unwrap();
        let named = Named::Tag { name, field: "add" };
        assert_eq!(named.field(), "add");
        let tag = Refusal::NO_PAGE.about(named);
        assert_eq!(tag.to_string(), "tag \"Garden\": no such page");
    }
}
