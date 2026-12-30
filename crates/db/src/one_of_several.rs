//! A refusal about some of the things that a request names, so that whoever sent them knows which ones they are.

use std::fmt;

use zettel_api::{DisplayName, EmailAddress, PageId, Person, TagName};

use crate::{DbError, Refusal};

/// How many of the things that can be meant a refusal lists.
pub(crate) const MOST_LISTED: u8 = 10;

/// Somebody who can be meant by a name, with what tells them from others who are called alike.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub person: Person,
    pub email: EmailAddress,
}

/// What a refusal is about. It repeats what the request says, and lists only what whoever has sent that may see: who
/// makes one says how that is held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Named {
    /// Some of `page_ids`: all for which the refusal is the reason.
    Pages(Vec<PageId>),
    /// The same, and the others do not need them: without these the request may be fine.
    Unfit(Vec<PageId>),
    /// One of the names of tags in `field`.
    Tag { name: TagName, field: &'static str },
    /// A name in `tags` that no tag has, and the names of the tags that have it as a part of theirs.
    UnknownTag { name: TagName, alike: Vec<TagName> },
    /// The place where the pages go, which `field` says.
    Place { field: &'static str },
    /// A name in `person` that is not that of one person, and who can be meant.
    Person {
        name: DisplayName,
        candidates: Vec<Candidate>,
    },
    /// The address in `email`.
    Address(EmailAddress),
}

/// The first of `all`, with commas between them.
fn listed<T>(all: &[T], write: impl Fn(&T) -> String) -> String {
    let most = usize::from(MOST_LISTED);
    let mut first: Vec<String> = all.iter().take(most).map(write).collect();
    if all.len() > most {
        first.push("and more".to_owned());
    }
    first.join(", ")
}

impl Named {
    /// The field of the request that it is in.
    #[must_use]
    pub fn field(&self) -> &'static str {
        match self {
            Self::Pages(_) | Self::Unfit(_) => "page_ids",
            Self::Tag { field, .. } | Self::Place { field } => field,
            Self::UnknownTag { .. } => "tags",
            Self::Person { .. } => "person",
            Self::Address(_) => "email",
        }
    }

    /// What whoever sent the request is told.
    #[must_use]
    pub fn says(&self, refusal: Refusal) -> String {
        format!("{self}: {}{}", refusal.message, self.advice())
    }

    /// What to do about it, after the refusal itself.
    fn advice(&self) -> String {
        match self {
            Self::Unfit(pages) if pages.len() == 1 => {
                ". Nothing was changed: send the request again without it".to_owned()
            }
            Self::Unfit(_) => {
                ". Nothing was changed: send the request again without them".to_owned()
            }
            Self::UnknownTag { alike, .. } if !alike.is_empty() => {
                let alike = listed(alike, |name| format!("\"{}\"", name.as_str()));
                format!(". These have it in their name: {alike}")
            }
            Self::Person { candidates, .. } if !candidates.is_empty() => {
                let candidates = listed(candidates, |Candidate { person, email }| {
                    let (name, id) = (person.display_name.as_str(), person.user_id.0);
                    format!("{name} <{}> (`user_id` {id})", email.as_str())
                });
                format!(". Say who is meant with `email` or `user_id`: {candidates}")
            }
            Self::Pages(_)
            | Self::Tag { .. }
            | Self::UnknownTag { .. }
            | Self::Place { .. }
            | Self::Person { .. }
            | Self::Address(_) => String::new(),
        }
    }
}

/// As a request says it. Whoever reads that has sent it.
impl fmt::Display for Named {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pages(pages) | Self::Unfit(pages) => {
                f.write_str(if pages.len() == 1 { "page " } else { "pages " })?;
                for (at, page) in pages.iter().enumerate() {
                    let comma = if at == 0 { "" } else { ", " };
                    write!(f, "{comma}{}", page.0)?;
                }
                Ok(())
            }
            Self::Tag { name, .. } | Self::UnknownTag { name, .. } => {
                write!(f, "tag \"{}\"", name.as_str())
            }
            Self::Place { field } => write!(f, "the place in `{field}`"),
            Self::Person { name, .. } => write!(f, "\"{}\"", name.as_str()),
            Self::Address(email) => write!(f, "\"{}\"", email.as_str()),
        }
    }
}

/// What `take` makes of each page of a request. If it refuses some, the answer is about all of those that it refuses for
/// the same reason as the first one, so that nobody has to ask again for each of them. `named` says what they are then.
pub(crate) fn all_or_none<Of, T>(
    pages: impl IntoIterator<Item = (PageId, Of)>,
    named: fn(Vec<PageId>) -> Named,
    mut take: impl FnMut(Of) -> Result<T, DbError>,
) -> Result<Vec<T>, DbError> {
    let (mut taken, mut refused) = (Vec::new(), Vec::new());
    for (page, of) in pages {
        match take(of) {
            Ok(one) => taken.push(one),
            Err(DbError::Refused(refusal)) => refused.push((page, refusal)),
            Err(
                other @ (DbError::RefusedNamed { .. }
                | DbError::Unavailable(_)
                | DbError::OutcomeUnknown(_)
                | DbError::Constraint { .. }
                | DbError::Internal(_)),
            ) => return Err(other),
        }
    }
    let Some((_, first)) = refused.first().copied() else {
        return Ok(taken);
    };
    let is_all = taken.is_empty();
    let alike = refused.into_iter().filter(|(_, other)| *other == first);
    let alike: Vec<PageId> = alike.map(|(page, _)| page).collect();
    // Without all of its pages there is no request.
    Err(first.about(if is_all {
        Named::Pages(alike)
    } else {
        named(alike)
    }))
}

impl Refusal {
    /// The same about something that the request names.
    pub(crate) fn about(self, named: Named) -> DbError {
        DbError::RefusedNamed {
            refusal: self,
            named,
        }
    }

    /// The same about one of the pages.
    pub(crate) fn about_page(self, page: PageId) -> DbError {
        self.about(Named::Pages(vec![page]))
    }
}

impl DbError {
    /// The same, and if it is a refusal, about something that the request names.
    pub(crate) fn about(self, named: Named) -> Self {
        match self {
            Self::Refused(refusal) => refusal.about(named),
            other @ (Self::RefusedNamed { .. }
            | Self::Unavailable(_)
            | Self::OutcomeUnknown(_)
            | Self::Constraint { .. }
            | Self::Internal(_)) => other,
        }
    }

    /// The same for a request that names one thing alone, by its address: that needs no telling which one it is.
    pub(crate) fn about_the_only_one(self) -> Self {
        match self {
            Self::RefusedNamed { refusal, .. } => Self::Refused(refusal),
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
    fn a_refusal_names_what_it_is_about_and_only_of_several() {
        let place = Named::Place {
            field: "parent_page_id",
        };
        let one = DbError::from(Refusal::NO_PAGE).about(place);
        assert_eq!(
            one.to_string(),
            "the place in `parent_page_id`: no such page"
        );
        // Whoever has said already what it is about knows better.
        let again = one.about(Named::Pages(vec![PageId::generate()]));
        assert!(again.to_string().starts_with("the place"), "{again}");
        let alone = again.about_the_only_one();
        assert_eq!(alone.to_string(), Refusal::NO_PAGE.message);
        let name = TagName::try_from("Garden".to_owned()).unwrap();
        let named = Named::Tag { name, field: "add" };
        assert_eq!(named.field(), "add");
        let tag = Refusal::NO_PAGE.about(named);
        assert_eq!(tag.to_string(), "tag \"Garden\": no such page");
    }

    #[test]
    fn what_can_be_meant_is_listed_up_to_ten() {
        let name = |n: usize| TagName::try_from(format!("Tag {n}")).unwrap();
        let about = |alike: usize| {
            let alike = (0..alike).map(name).collect();
            let named = Named::UnknownTag {
                name: name(100),
                alike,
            };
            assert_eq!(named.field(), "tags");
            Refusal::NO_SUCH_TAG.about(named).to_string()
        };
        let none = "tag \"Tag 100\": you can see no tag with this name";
        assert_eq!(about(0), none);
        let one = format!("{none}. These have it in their name: \"Tag 0\"");
        assert_eq!(about(1), one);
        assert!(about(10).ends_with("\"Tag 9\""));
        assert!(about(11).ends_with("\"Tag 9\", and more"));
    }

    /// Ten old ids among a hundred take one more request, and not ten.
    #[test]
    fn all_that_are_refused_for_one_reason_are_named_at_once() {
        let [a, b, c, d] = [(); 4].map(|()| PageId::generate());
        let refused = |page| match page {
            it if it == b || it == d => Err(Refusal::NO_PAGE.into()),
            it if it == c => Err(Refusal::PAGE_TRASHED.into()),
            it => Ok::<_, DbError>(it),
        };
        let each = |pages: &[PageId]| {
            let pages: Vec<_> = pages.iter().map(|page| (*page, *page)).collect();
            all_or_none(pages, Named::Unfit, refused)
        };
        assert_eq!(each(&[a, a]).unwrap(), [a, a]);
        let two = each(&[a, b, c, d]).unwrap_err().to_string();
        let words = format!("pages {}, {}: no such page. ", b.0, d.0);
        assert!(
            two.starts_with(&words) && two.ends_with("without them"),
            "{two}"
        );
        let one = each(&[c, a, b]).unwrap_err().to_string();
        let words = format!("page {}: this page is in the trash. ", c.0);
        assert!(
            one.starts_with(&words) && one.ends_with("without it"),
            "{one}"
        );
        // There is nothing to leave out.
        let alone = each(&[b]).unwrap_err().to_string();
        assert_eq!(alone, format!("page {}: no such page", b.0));
    }
}
