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
    /// Pages that are refused for different reasons.
    Mixed(Mixed),
    /// One of the names of tags in `field`.
    Tag { name: TagName, field: &'static str },
    /// A name in `tags` that no tag has, and the names of the tags that have it as a part of theirs.
    UnknownTag { name: TagName, alike: Vec<TagName> },
    /// Something that a request says about the value of a property, in the words of the request, and what it could say
    /// instead: names that the caller may see.
    Said {
        words: String,
        field: &'static str,
        choices: Vec<String>,
    },
    /// The place where the pages go, which `field` says.
    Place { field: &'static str },
    /// A name that is not that of one person, and who can be meant.
    Person {
        name: DisplayName,
        candidates: Vec<Candidate>,
        said: PersonSaid,
    },
    /// An address that nobody has.
    Address {
        email: EmailAddress,
        said: PersonSaid,
    },
}

/// Where a request names a person, and so what else could name them there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PersonSaid {
    /// Who a page or a space is shared with. There is a field for a name, one for an address and one for an id.
    ShareWith,
    /// `created_by` of a search, which takes a name or an address.
    CreatedBy,
    /// A value of a property, in this field. It takes a name, an address or an id.
    Value(&'static str),
}

impl PersonSaid {
    pub(crate) fn name_field(self) -> &'static str {
        match self {
            Self::ShareWith => "person",
            Self::CreatedBy => "created_by",
            Self::Value(field) => field,
        }
    }

    fn address_field(self) -> &'static str {
        match self {
            Self::ShareWith => "email",
            Self::CreatedBy => "created_by",
            Self::Value(field) => field,
        }
    }

    /// Whom of these to name instead, in the words of the request.
    fn choice(self, candidates: &[Candidate]) -> String {
        let (with, has_ids) = match self {
            Self::ShareWith => ("say so with `email` or `user_id`", true),
            Self::CreatedBy => ("send their email address in `created_by`", false),
            Self::Value(_) => ("say their email address or their id", true),
        };
        let candidates = listed(candidates, |Candidate { person, email }| {
            let (name, id) = (person.display_name.as_str(), person.user_id.0);
            let id = if has_ids {
                format!(" (`user_id` {id})")
            } else {
                String::new()
            };
            format!("{name} <{}>{id}", email.as_str())
        });
        format!(". If one of these is meant, {with}: {candidates}")
    }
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

/// Some of `page_ids` and why each of them is refused, for two reasons or more. Only `all_or_none` makes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mixed {
    /// Those for which the refusal itself is the reason.
    first: Vec<PageId>,
    /// The others, once for each reason, in the order in which the request comes to these.
    others: Vec<(Refusal, Vec<PageId>)>,
    rest: Rest,
}

/// What there is to say about the pages of a request that are not refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rest {
    /// As for [`Named::Unfit`].
    MayGo,
    /// As for [`Named::Pages`].
    NotSaid,
}

impl Named {
    /// The same, and others of the pages that are refused for reasons of their own.
    fn and(self, others: Vec<(Refusal, Vec<PageId>)>) -> Self {
        let (first, rest) = match self {
            Self::Unfit(first) if !others.is_empty() => (first, Rest::MayGo),
            Self::Pages(first) if !others.is_empty() => (first, Rest::NotSaid),
            alone @ (Self::Pages(_)
            | Self::Unfit(_)
            | Self::Mixed(_)
            | Self::Tag { .. }
            | Self::UnknownTag { .. }
            | Self::Said { .. }
            | Self::Place { .. }
            | Self::Person { .. }
            | Self::Address { .. }) => return alone,
        };
        Self::Mixed(Mixed {
            first,
            others,
            rest,
        })
    }

    /// The field of the request that it is in.
    #[must_use]
    pub fn field(&self) -> &'static str {
        match self {
            Self::Pages(_) | Self::Unfit(_) | Self::Mixed(_) => "page_ids",
            Self::Tag { field, .. } | Self::Place { field } | Self::Said { field, .. } => field,
            Self::UnknownTag { .. } => "tags",
            Self::Person { said, .. } => said.name_field(),
            Self::Address { said, .. } => said.address_field(),
        }
    }

    /// What whoever sent the request is told.
    #[must_use]
    pub fn says(&self, refusal: Refusal) -> String {
        let others = match self {
            Self::Mixed(mixed) => mixed.others.as_slice(),
            Self::Pages(_)
            | Self::Unfit(_)
            | Self::Tag { .. }
            | Self::UnknownTag { .. }
            | Self::Said { .. }
            | Self::Place { .. }
            | Self::Person { .. }
            | Self::Address { .. } => &[],
        };
        let others = others.iter();
        let others = others.map(|(why, pages)| format!("; {}: {}", Listed(pages), why.message));
        let others: Vec<String> = others.collect();
        let (first, advice) = (refusal.message, self.advice());
        format!("{self}: {first}{}{advice}", others.concat())
    }

    /// What to do about it, after the refusal itself.
    fn advice(&self) -> String {
        match self {
            Self::Unfit(pages) if pages.len() == 1 => {
                ". Nothing was changed: send the request again without it".to_owned()
            }
            Self::Unfit(_)
            | Self::Mixed(Mixed {
                rest: Rest::MayGo, ..
            }) => ". Nothing was changed: send the request again without them".to_owned(),
            Self::UnknownTag { alike, .. } if !alike.is_empty() => {
                let alike = listed(alike, |name| format!("\"{}\"", name.as_str()));
                format!(". These have it in their name: {alike}")
            }
            Self::Said { choices, .. } if !choices.is_empty() => {
                format!(
                    ". There are: {}",
                    listed(choices, |name| format!("\"{name}\""))
                )
            }
            Self::Person {
                candidates, said, ..
            } if !candidates.is_empty() => said.choice(candidates),
            Self::Pages(_)
            | Self::Mixed(Mixed {
                rest: Rest::NotSaid,
                ..
            })
            | Self::Tag { .. }
            | Self::UnknownTag { .. }
            | Self::Said { .. }
            | Self::Place { .. }
            | Self::Person { .. }
            | Self::Address { .. } => String::new(),
        }
    }
}

/// Pages by the ids that the request has.
struct Listed<'a>(&'a [PageId]);

impl fmt::Display for Listed<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self(pages) = self;
        f.write_str(if pages.len() == 1 { "page " } else { "pages " })?;
        for (at, page) in pages.iter().enumerate() {
            let comma = if at == 0 { "" } else { ", " };
            write!(f, "{comma}{}", page.0)?;
        }
        Ok(())
    }
}

/// As a request says it. Whoever reads that has sent it. Of pages with different reasons these are the first ones.
impl fmt::Display for Named {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pages(pages) | Self::Unfit(pages) | Self::Mixed(Mixed { first: pages, .. }) => {
                Listed(pages).fmt(f)
            }
            Self::Tag { name, .. } | Self::UnknownTag { name, .. } => {
                write!(f, "tag \"{}\"", name.as_str())
            }
            Self::Place { field } => write!(f, "the place in `{field}`"),
            Self::Said { words, .. } => f.write_str(words),
            Self::Person { name, .. } => write!(f, "\"{}\"", name.as_str()),
            Self::Address { email, .. } => write!(f, "\"{}\"", email.as_str()),
        }
    }
}

/// The pages for each reason, in the order in which the request comes to these.
fn by_reason(refused: Vec<(PageId, Refusal)>) -> Vec<(Refusal, Vec<PageId>)> {
    let mut reasons: Vec<(Refusal, Vec<PageId>)> = Vec::new();
    for (page, why) in refused {
        match reasons.iter_mut().find(|(known, _)| *known == why) {
            Some((_, pages)) => pages.push(page),
            None => reasons.push((why, vec![page])),
        }
    }
    reasons
}

/// What `take` makes of each page of a request. If it refuses some, the answer is about all of them, each with its reason,
/// so that nobody has to ask again for each of them. It is the refusal of the first one. A page that the caller cannot see
/// has the same reason as one that is not there, so the two are together. `named` says what they are then.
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
    let mut reasons = by_reason(refused).into_iter();
    let Some((first, alike)) = reasons.next() else {
        return Ok(taken);
    };
    // Without all of its pages there is no request.
    let named = if taken.is_empty() {
        Named::Pages(alike)
    } else {
        named(alike)
    };
    Err(first.about(named.and(reasons.collect())))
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

    /// Whoever has only a part of a name in theirs is listed too, and nobody need be meant.
    #[test]
    fn people_who_can_be_meant_are_no_choice_that_has_to_be_made() {
        let name = |text: &str| DisplayName::try_from(text.to_owned()).unwrap();
        let person = Person {
            user_id: zettel_api::UserId::generate(),
            display_name: name("Annabelle"),
        };
        let id = person.user_id.0;
        let email = EmailAddress::try_from("belle@example.com".to_owned()).unwrap();
        let named = Named::Person {
            name: name("Anna"),
            candidates: vec![Candidate { person, email }],
            said: PersonSaid::ShareWith,
        };
        let said = Refusal::NOBODY_CALLED_THIS.about(named.clone()).to_string();
        let words = format!(
            ". If one of these is meant, say so with `email` or `user_id`: Annabelle <belle@example.com> (`user_id` {id})"
        );
        assert!(said.ends_with(&words), "{said}");
        // A search has no field for the id of somebody.
        let Named::Person {
            name, candidates, ..
        } = named
        else {
            panic!("it is no person");
        };
        let named = Named::Person {
            name,
            candidates,
            said: PersonSaid::CreatedBy,
        };
        assert_eq!(named.field(), "created_by");
        let said = Refusal::NOBODY_CALLED_THIS.about(named).to_string();
        let words = "send their email address in `created_by`: Annabelle <belle@example.com>";
        assert!(said.ends_with(words), "{said}");
    }

    /// Ten old ids among a hundred take one more request, and not ten, whatever is wrong with each.
    #[test]
    fn all_that_are_refused_are_named_at_once_with_their_reasons() {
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
        let two = each(&[a, b, d]).unwrap_err().to_string();
        let words = format!("pages {}, {}: no such page. ", b.0, d.0);
        assert!(
            two.starts_with(&words) && two.ends_with("without them"),
            "{two}"
        );
        // The code is that of the first one.
        for (asked, code, words) in [
            (
                [a, b, c, d],
                Refusal::NO_PAGE.code,
                format!(
                    "pages {}, {}: no such page; page {}: this page is in the trash. ",
                    b.0, d.0, c.0
                ),
            ),
            (
                [c, d, a, b],
                Refusal::PAGE_TRASHED.code,
                format!(
                    "page {}: this page is in the trash; pages {}, {}: no such page. ",
                    c.0, d.0, b.0
                ),
            ),
        ] {
            let refused = each(&asked).unwrap_err();
            let said = refused.to_string();
            assert!(
                said.starts_with(&words) && said.ends_with("without them"),
                "{said}"
            );
            let DbError::RefusedNamed { refusal, named } = refused else {
                panic!("it is about nothing");
            };
            assert_eq!((refusal.code, named.field()), (code, "page_ids"));
        }
        let one = each(&[c, a]).unwrap_err().to_string();
        let words = format!("page {}: this page is in the trash. ", c.0);
        assert!(
            one.starts_with(&words) && one.ends_with("without it"),
            "{one}"
        );
        // There is nothing to leave out.
        let alone = each(&[b]).unwrap_err().to_string();
        assert_eq!(alone, format!("page {}: no such page", b.0));
        let both = each(&[b, c]).unwrap_err().to_string();
        let words = "this page is in the trash";
        assert_eq!(
            both,
            format!("page {}: no such page; page {}: {words}", b.0, c.0)
        );
    }
}
