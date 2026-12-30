//! A refusal about some of the things that a request names, so that whoever sent them knows which ones they are.

use std::fmt;

use zettel_api::{PageId, TagName};

use crate::{DbError, Refusal};

/// What a refusal is about.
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
    /// The place where the pages go, which `field` says.
    Place { field: &'static str },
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
            | Self::Place { .. }) => return alone,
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
            Self::Tag { field, .. } | Self::Place { field } => field,
        }
    }

    /// What whoever sent the request is told.
    #[must_use]
    pub fn says(&self, refusal: Refusal) -> String {
        let advice = match self {
            Self::Unfit(pages) if pages.len() == 1 => {
                ". Nothing was changed: send the request again without it"
            }
            Self::Unfit(_)
            | Self::Mixed(Mixed {
                rest: Rest::MayGo, ..
            }) => ". Nothing was changed: send the request again without them",
            Self::Pages(_)
            | Self::Mixed(Mixed {
                rest: Rest::NotSaid,
                ..
            })
            | Self::Tag { .. }
            | Self::Place { .. } => "",
        };
        let others = match self {
            Self::Mixed(mixed) => mixed.others.as_slice(),
            Self::Pages(_) | Self::Unfit(_) | Self::Tag { .. } | Self::Place { .. } => &[],
        };
        let others = others.iter();
        let others = others.map(|(why, pages)| format!("; {}: {}", Listed(pages), why.message));
        let others: Vec<String> = others.collect();
        format!("{self}: {}{}{advice}", refusal.message, others.concat())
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
            Self::Tag { name, .. } => write!(f, "tag \"{}\"", name.as_str()),
            Self::Place { field } => write!(f, "the place in `{field}`"),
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
