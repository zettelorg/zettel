//! Tags by their names, as somebody says them who has not looked up what there is.
//!
//! A name is the tag that is written so. If there is none, it is one that differs in case only, and then one that also
//! differs in accents. Only if there is none of these either is it a new tag.

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{ApiErrorCode, TagId, TagName, WorkspaceRole};
use zettel_text::FoldedName;

use super::read::seen_tags;
use super::write::ensure_tags;
use crate::access::as_reader;
use crate::codec::decode;
use crate::tenancy::read_all;
use crate::write::WorkspaceTx;
use crate::{Db, DbError, Named, Refusal, Scope};

impl Refusal {
    /// For a name of a tag from somebody who cannot make one: a guest, or a program that may only go into one space. It
    /// says the same of a tag that they do not see.
    pub(crate) const NO_TAG_TO_USE: Self = Self::new(
        ApiErrorCode::NotFound,
        "you can see no tag with this name, and you cannot make one here: `list_tags` says which there are",
    );
}

/// A tag that somebody can name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NamedTag {
    pub(super) id: TagId,
    pub(super) name: TagName,
}

#[derive(FromRow)]
struct NamedRow {
    id: Uuid,
    name: String,
}

impl TryFrom<NamedRow> for NamedTag {
    type Error = DbError;

    fn try_from(row: NamedRow) -> Result<Self, DbError> {
        Ok(Self {
            id: TagId(row.id),
            name: decode(row.name)?,
        })
    }
}

/// The tags that somebody can name, each with its name in the form in which names are compared.
#[derive(Debug, Default)]
pub(crate) struct KnownTags(Vec<(NamedTag, FoldedName)>);

impl KnownTags {
    fn new(tags: Vec<NamedTag>) -> Self {
        let folded = |tag: NamedTag| {
            let name = FoldedName::of(tag.name.as_str());
            (tag, name)
        };
        Self(tags.into_iter().map(folded).collect())
    }

    /// The tag that `name` means, if there is one.
    fn find(&self, name: &TagName) -> Option<&NamedTag> {
        let lower = name.as_str().to_lowercase();
        let folded = FoldedName::of(name.as_str());
        let as_written = self.0.iter().find(|(tag, _)| tag.name == *name);
        let in_any_case = || {
            let mut all = self.0.iter();
            all.find(|(tag, _)| tag.name.as_str().to_lowercase() == lower)
        };
        let in_any_accents = || self.0.iter().find(|(_, known)| *known == folded);
        let found = as_written.or_else(in_any_case).or_else(in_any_accents);
        found.map(|(tag, _)| tag)
    }

    /// Those that `names` mean, each once, and the names that mean none, each once as well.
    fn sort_out(&self, names: &[TagName]) -> (Vec<NamedTag>, Vec<TagName>) {
        let mut found: Vec<NamedTag> = Vec::new();
        let mut unknown: Vec<(TagName, FoldedName)> = Vec::new();
        for name in names {
            if let Some(tag) = self.find(name) {
                if !found.contains(tag) {
                    found.push(tag.clone());
                }
                continue;
            }
            // Two new names that are one tag make one, which is written as the first of them.
            let folded = FoldedName::of(name.as_str());
            if unknown.iter().all(|(_, other)| *other != folded) {
                unknown.push((name.clone(), folded));
            }
        }
        (found, unknown.into_iter().map(|(name, _)| name).collect())
    }
}

/// What `names` are about for this caller. Every tag of the workspace for whoever can make one, read with the lock held,
/// so that nobody makes one beside it that differs in accents. For everybody else those of `seen` that are still there.
async fn known_now(tx: &mut WorkspaceTx, seen: KnownTags) -> Result<KnownTags, DbError> {
    if makes_tags(tx) {
        let all = "SELECT o.id, o.name FROM property_options o
                     JOIN properties t ON t.workspace_id = $1 AND t.id = o.property_id AND t.role = 'tags'
                    WHERE o.workspace_id = $1 ORDER BY lower(o.name), o.id";
        let rows: Vec<NamedRow> = sqlx::query_as(all)
            .bind(tx.scope().workspace_id().0)
            .fetch_all(tx.conn())
            .await?;
        return Ok(KnownTags::new(read_all(rows)?));
    }
    let ids: Vec<Uuid> = seen.0.iter().map(|(tag, _)| tag.id.0).collect();
    let there: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM property_options WHERE workspace_id = $1 AND id = ANY($2)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(ids)
    .fetch_all(tx.conn())
    .await?;
    let mut seen = seen;
    seen.0.retain(|(tag, _)| there.contains(&tag.id.0));
    Ok(seen)
}

/// Whether the caller can make a tag, by the rule of the route that makes one: a member who is no guest, but not by a
/// program that may only go into one space.
fn makes_tags(tx: &WorkspaceTx) -> bool {
    !tx.scope().is_confined() && tx.require(WorkspaceRole::Member).is_ok()
}

/// The tags that somebody names in one change, as they are while the lock of the workspace is held.
#[derive(Debug)]
pub(super) struct NamesOfTags {
    known: KnownTags,
}

impl NamesOfTags {
    /// `seen` is what [`Db::tags_to_name`] gave before the lock was taken.
    pub(super) async fn new(tx: &mut WorkspaceTx, seen: KnownTags) -> Result<Self, DbError> {
        let known = known_now(tx, seen).await?;
        Ok(Self { known })
    }

    /// The tags to put on a page that `names` mean, each once. Makes those that are not there. `field` is where the request
    /// has the names.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_TAG_TO_USE`] about the first name that a caller does not know who cannot make a tag. `conflict` if
    /// the workspace would have more than 5,000 tags. Otherwise fails if a query fails.
    pub(super) async fn to_put(
        &mut self,
        tx: &mut WorkspaceTx,
        names: &[TagName],
        field: &'static str,
    ) -> Result<Vec<NamedTag>, DbError> {
        let (mut tags, new) = self.known.sort_out(names);
        if let Some(name) = new.first()
            && !makes_tags(tx)
        {
            let name = name.clone();
            return Err(Refusal::NO_TAG_TO_USE.about(Named::Tag { name, field }));
        }
        let made = ensure_tags(tx, &new).await?;
        let made = made.into_iter().zip(new);
        let made: Vec<_> = made.map(|(id, name)| NamedTag { id, name }).collect();
        tags.extend(made.iter().cloned());
        self.known.0.extend(KnownTags::new(made).0);
        Ok(tags)
    }

    /// The tags to take off a page. A name that means none is on no page, so there is nothing to do about it.
    pub(super) fn to_take(&self, names: &[TagName]) -> Vec<NamedTag> {
        self.known.sort_out(names).0
    }
}

impl Db {
    /// The tags that a caller can name who cannot make one, for [`NamesOfTags`]. It is asked before the lock of the workspace
    /// is taken, because it takes a while for a guest and a tag on a hundred thousand pages.
    pub(crate) async fn tags_to_name(&self, scope: &Scope) -> Result<KnownTags, DbError> {
        let sql = concat!(
            seen_tags!(),
            "SELECT id, name FROM seen ORDER BY lower(name), id"
        );
        let rows = as_reader::<NamedRow>(sql, scope);
        Ok(KnownTags::new(read_all(rows.fetch_all(&self.pool).await?)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(text: &str) -> TagName {
        TagName::try_from(text.to_owned()).unwrap()
    }

    fn known(names: &[&str]) -> KnownTags {
        let tag = |text: &&str| NamedTag {
            id: TagId::generate(),
            name: name(text),
        };
        KnownTags::new(names.iter().map(tag).collect())
    }

    #[test]
    fn a_name_is_the_tag_that_is_most_like_it() {
        let known = known(&["Cafe", "Café", "C", "C++", "Straße"]);
        for (said, meant) in [
            ("Cafe", Some("Cafe")),
            ("Café", Some("Café")),
            ("CAFÉ", Some("Café")),
            ("cafe", Some("Cafe")),
            // Neither is written so, whatever the case.
            ("Cafè", Some("Cafe")),
            ("c++", Some("C++")),
            ("strasse", Some("Straße")),
            ("Caf", None),
        ] {
            let found = known.find(&name(said)).map(|tag| tag.name.as_str());
            assert_eq!(found, meant, "{said}");
        }
    }

    #[test]
    fn names_that_mean_one_tag_are_one() {
        let known = known(&["Garden"]);
        let names = ["garden", "Café", "Garden", "CAFE", "Soup"].map(name);
        let (found, new) = known.sort_out(&names);
        let found: Vec<_> = found.iter().map(|tag| tag.name.as_str()).collect();
        assert_eq!(found, ["Garden"]);
        assert_eq!(new, ["Café", "Soup"].map(name));
    }
}
