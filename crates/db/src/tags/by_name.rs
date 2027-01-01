//! Tags by their names, as somebody says them who has not looked up what there is.
//!
//! A name is the tag that is written so. If there is none, it is one that differs in case only, and then one that also
//! differs in accents. Only if there is none of these either is it a new tag. Whoever puts tags on pages and whoever
//! searches by them ask this one place ([`KnownTags::meant_by`]), and a search makes no tag.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use sqlx::{FromRow, PgExecutor};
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

    /// For whoever names a tag to find what has it. It does not say whether there is one that they may not know of.
    pub(crate) const NO_SUCH_TAG: Self = Self::new(
        ApiErrorCode::BadRequest,
        "you can see no tag with this name",
    );
}

/// A tag that somebody can name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NamedTag {
    pub(crate) id: TagId,
    pub(crate) name: TagName,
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

/// The tags that somebody can name, by the forms in which names are compared. A workspace may have thousands, and one
/// request two hundred names, while everybody else waits. So each tag is folded once at most, and only if some name is
/// none of them in any case.
#[derive(Debug, Default)]
struct KnownTags {
    tags: Vec<NamedTag>,
    in_any_case: HashMap<String, Vec<usize>>,
    in_any_accents: OnceLock<HashMap<FoldedName, Vec<usize>>>,
}

impl KnownTags {
    fn new(tags: Vec<NamedTag>) -> Self {
        let mut in_any_case: HashMap<String, Vec<usize>> = HashMap::with_capacity(tags.len());
        for (at, tag) in tags.iter().enumerate() {
            let name = tag.name.as_str().to_lowercase();
            in_any_case.entry(name).or_default().push(at);
        }
        Self {
            tags,
            in_any_case,
            in_any_accents: OnceLock::new(),
        }
    }

    /// Where the tags are, by how they are written without case and accents.
    fn by_plain_letters(&self) -> &HashMap<FoldedName, Vec<usize>> {
        self.in_any_accents.get_or_init(|| {
            let mut folded: HashMap<_, Vec<usize>> = HashMap::with_capacity(self.tags.len());
            for (at, tag) in self.tags.iter().enumerate() {
                let name = FoldedName::of(tag.name.as_str());
                folded.entry(name).or_default().push(at);
            }
            folded
        })
    }

    fn at(&self, places: Option<&Vec<usize>>) -> Vec<&NamedTag> {
        let places = places.into_iter().flatten();
        places.filter_map(|at| self.tags.get(*at)).collect()
    }

    /// The tags that `name` can mean, which are all as much like it: the one that is written so, or else those that differ
    /// in case only, or else those that differ in accents as well.
    fn meant_by(&self, name: &TagName) -> Vec<&NamedTag> {
        let in_any_case = self.at(self.in_any_case.get(&name.as_str().to_lowercase()));
        if let Some(as_written) = in_any_case.iter().find(|tag| tag.name == *name) {
            return vec![as_written];
        }
        if !in_any_case.is_empty() {
            return in_any_case;
        }
        self.at(self.by_plain_letters().get(&FoldedName::of(name.as_str())))
    }

    /// The one tag that `name` means where it can be only one, if there is any.
    fn find(&self, name: &TagName) -> Option<&NamedTag> {
        self.meant_by(name).into_iter().next()
    }

    /// The names of the tags that have this one as a part of theirs.
    fn with_part(&self, name: &TagName) -> Vec<TagName> {
        let part = FoldedName::of(name.as_str());
        let has_it = |tag: &&NamedTag| FoldedName::of(tag.name.as_str()).contains(&part);
        let tags = self.tags.iter().filter(has_it);
        tags.map(|tag| tag.name.clone()).collect()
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

/// What was read about tags before the lock of the workspace was taken.
#[derive(Debug)]
pub(crate) enum TagsBefore {
    /// The caller could make tags, so all of them are read under the lock.
    NotAsked,
    /// Those that the caller could name, who cannot make one.
    Seen(Vec<NamedTag>),
}

/// The tags that a caller can name who cannot make one.
async fn seen_by(conn: impl PgExecutor<'_>, scope: &Scope) -> Result<Vec<NamedTag>, DbError> {
    let sql = concat!(
        seen_tags!(),
        "SELECT id, name FROM seen ORDER BY lower(name), id"
    );
    read_all(as_reader::<NamedRow>(sql, scope).fetch_all(conn).await?)
}

/// The tags that this caller can name now. Every one of the workspace for whoever can make one, read with the lock held,
/// so that nobody makes one beside it that differs in accents. For everybody else those that they saw and that are still
/// there.
async fn known_now(tx: &mut WorkspaceTx, before: TagsBefore) -> Result<KnownTags, DbError> {
    if makes_tags(tx.scope()) {
        let all = "SELECT o.id, o.name FROM property_options o
                     JOIN properties t ON t.workspace_id = $1 AND t.id = o.property_id AND t.role = 'tags'
                    WHERE o.workspace_id = $1 ORDER BY lower(o.name), o.id";
        let rows: Vec<NamedRow> = sqlx::query_as(all)
            .bind(tx.scope().workspace_id().0)
            .fetch_all(tx.conn())
            .await?;
        return Ok(KnownTags::new(read_all(rows)?));
    }
    let mut seen = match before {
        TagsBefore::Seen(seen) => seen,
        // They have become a guest since then.
        TagsBefore::NotAsked => {
            let scope = tx.scope().clone();
            return Ok(KnownTags::new(seen_by(tx.conn(), &scope).await?));
        }
    };
    let ids: Vec<Uuid> = seen.iter().map(|tag| tag.id.0).collect();
    let there: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM property_options WHERE workspace_id = $1 AND id = ANY($2)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(ids)
    .fetch_all(tx.conn())
    .await?;
    let there: HashSet<Uuid> = there.into_iter().collect();
    seen.retain(|tag| there.contains(&tag.id.0));
    Ok(KnownTags::new(seen))
}

/// Whether the caller can make a tag, by the rule of the route that makes one: a member who is no guest, but not by a
/// program that may only go into one space.
fn makes_tags(scope: &Scope) -> bool {
    !scope.is_confined() && scope.require(WorkspaceRole::Member).is_ok()
}

/// The tags that somebody names in one change, as they are while the lock of the workspace is held.
#[derive(Debug)]
pub(crate) struct NamesOfTags {
    known: KnownTags,
}

impl NamesOfTags {
    /// `before` is what [`Db::tags_to_name`] gave before the lock was taken.
    pub(crate) async fn new(tx: &mut WorkspaceTx, before: TagsBefore) -> Result<Self, DbError> {
        let known = known_now(tx, before).await?;
        Ok(Self { known })
    }

    /// The tags to put on a page that `names` mean, each once. Makes those that are not there. `field` is where the request
    /// has the names.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_TAG_TO_USE`] about the first name that a caller does not know who cannot make a tag. `conflict` if
    /// the workspace would have more than 5,000 tags. Otherwise fails if a query fails.
    pub(crate) async fn find_or_make(
        &mut self,
        tx: &mut WorkspaceTx,
        names: &[TagName],
        field: &'static str,
    ) -> Result<Vec<NamedTag>, DbError> {
        let (mut tags, new) = self.known.sort_out(names);
        if let Some(name) = new.first()
            && !makes_tags(tx.scope())
        {
            let name = name.clone();
            return Err(Refusal::NO_TAG_TO_USE.about(Named::Tag { name, field }));
        }
        // Whoever cannot make a tag comes here as well, with names of tags that are there.
        if new.is_empty() {
            return Ok(tags);
        }
        let made = ensure_tags(tx, &new).await?;
        let made = made.into_iter().zip(new);
        let made: Vec<_> = made.map(|(id, name)| NamedTag { id, name }).collect();
        tags.extend(made.iter().cloned());
        let known = std::mem::take(&mut self.known.tags);
        self.known = KnownTags::new(known.into_iter().chain(made).collect());
        Ok(tags)
    }

    /// Those that these names mean, as [`NamesOfTags::find_or_make`] finds them. A name that means none is left out.
    pub(crate) fn meant_by(&self, names: &[TagName]) -> Vec<NamedTag> {
        self.known.sort_out(names).0
    }

    /// Whether there is a tag with this id that the caller can name.
    pub(crate) fn has(&self, id: TagId) -> bool {
        self.known.tags.iter().any(|tag| tag.id == id)
    }

    /// The tags to take off a page, each once. If a name means several, no page has any of them afterwards. One that means
    /// none is on no page, so there is nothing to do about it.
    pub(crate) fn to_take(&self, names: &[TagName]) -> Vec<NamedTag> {
        let mut tags: Vec<NamedTag> = Vec::new();
        for tag in names.iter().flat_map(|name| self.known.meant_by(name)) {
            if !tags.contains(tag) {
                tags.push(tag.clone());
            }
        }
        tags
    }
}

impl Db {
    /// What a caller can name who cannot make a tag, for [`NamesOfTags`]. It is asked before the lock of the workspace
    /// is taken, because it takes a while for a guest and a tag on a hundred thousand pages. Nobody else is asked about.
    pub(crate) async fn tags_to_name(&self, scope: &Scope) -> Result<TagsBefore, DbError> {
        if makes_tags(scope) {
            return Ok(TagsBefore::NotAsked);
        }
        Ok(TagsBefore::Seen(seen_by(&self.pool, scope).await?))
    }

    /// The tags with these names, of those that [`Db::tags`] gives the caller, for a search. If several are as much like a
    /// name, all of them are meant.
    ///
    /// # Errors
    ///
    /// `Refusal::NO_SUCH_TAG` about the first name that means none. It lists only tags that the caller may know of.
    /// Otherwise fails if the query fails.
    pub async fn tags_called(
        &self,
        scope: &Scope,
        names: &[TagName],
    ) -> Result<Vec<TagId>, DbError> {
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let known = KnownTags::new(seen_by(&self.pool, scope).await?);
        let mut found = Vec::new();
        for name in names {
            let meant = known.meant_by(name);
            if meant.is_empty() {
                let (name, alike) = (name.clone(), known.with_part(name));
                return Err(Refusal::NO_SUCH_TAG.about(Named::UnknownTag { name, alike }));
            }
            found.extend(meant.iter().map(|tag| tag.id));
        }
        Ok(found)
    }
}

/// The tags that each of these names means, in their order, of those that the caller may know of. None for a name that means
/// none.
pub(crate) async fn tags_meant(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    names: &[TagName],
) -> Result<Vec<Vec<TagId>>, DbError> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let known = KnownTags::new(seen_by(conn, scope).await?);
    let meant = names.iter().map(|name| known.meant_by(name));
    Ok(meant
        .map(|tags| tags.iter().map(|tag| tag.id).collect())
        .collect())
}

/// Those of these tags that the caller may know of.
pub(crate) async fn known_tags(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    ids: &[Uuid],
) -> Result<HashSet<Uuid>, DbError> {
    let sql = concat!(seen_tags!(), "SELECT id FROM seen WHERE id = ANY($5)");
    let found: Vec<(Uuid,)> = as_reader(sql, scope).bind(ids).fetch_all(conn).await?;
    Ok(found.into_iter().map(|(id,)| id).collect())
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
        // Whoever can take several gets all that are as much like it.
        let several = |said| {
            let meant = known.meant_by(&name(said)).into_iter();
            meant.map(|tag| tag.name.as_str()).collect::<Vec<_>>()
        };
        assert_eq!(several("Cafè"), ["Cafe", "Café"]);
        assert_eq!(several("CAFÉ"), ["Café"]);
        assert_eq!(known.with_part(&name("Caf")), ["Cafe", "Café"].map(name));
    }

    /// Whoever takes a tag off by a name that can mean two is promised that none is left. To put on, one is enough.
    #[test]
    fn all_that_a_name_means_are_taken_off_and_one_is_put_on() {
        let known = known(&["Cafe", "Café", "Soup"]);
        let names = NamesOfTags { known };
        let taken = |said: &[&str]| {
            let said: Vec<_> = said.iter().map(|text| name(text)).collect();
            let tags = names.to_take(&said);
            tags.iter()
                .map(|tag| tag.name.as_str().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(taken(&["Cafè", "cafe", "Nowhere"]), ["Cafe", "Café"]);
        assert_eq!(taken(&["Café"]), ["Café"]);
        let (put, new) = names.known.sort_out(&[name("Cafè")]);
        assert_eq!((put.len(), new.len()), (1, 0));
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
