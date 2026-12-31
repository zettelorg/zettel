//! Whatever a value names, found by the words of a request: options and tags by name, people by who they are, pages by their
//! ids. An id is taken as it is only if the caller may know of what it stands for, if the cell has it already, or if they have
//! taken it out of the cell themselves: an answer has given it to them, to undo that.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::types::Uuid;
use zettel_api::{
    ApiErrorCode, IdText, OptionId, PageId, Property, PropertyId, PropertyKind, SaidPerson, TagId,
    TagName,
};

use super::cell::Cell;
use crate::access::{Seen, pages_seen, people_by_words};
use crate::tags::{NamesOfTags, TagsBefore};
use crate::write::WorkspaceTx;
use crate::{DbError, Named, PersonSaid, Refusal};

impl Refusal {
    const NO_OPTION: Self = Self::new(
        ApiErrorCode::BadRequest,
        "the property has no such option, and `create_option` makes one",
    );
    const NO_MEMBER: Self = Self::new(
        ApiErrorCode::BadRequest,
        "you can see nobody here with this id",
    );
    const NO_NAME: Self = Self::new(
        ApiErrorCode::BadRequest,
        "it is neither `me`, an email address, a name nor an id",
    );
    const NO_TAG_NAME: Self = Self::new(ApiErrorCode::BadRequest, "it is no name of a tag");
    const NO_TAG_HERE: Self =
        Self::new(ApiErrorCode::BadRequest, "you can see no tag with this id");
    const NO_SUCH_PAGE: Self = Self::new(
        ApiErrorCode::BadRequest,
        "you can see no such page, or it is in the trash: name a page by its id or its address",
    );
}

/// The id of what somebody means by one of these words, as an option is meant: written so, or else in any case.
pub(crate) fn option_called(property: &Property, word: &str) -> Option<OptionId> {
    let options = property.options.as_deref().unwrap_or_default();
    if let Some(id) = IdText::Id.read(word) {
        let found = options.iter().find(|option| option.id.0 == id);
        if let Some(option) = found {
            return Some(option.id);
        }
    }
    let word = word.trim();
    let same = options.iter().find(|option| option.name.as_str() == word);
    let alike = |option: &&zettel_api::PropertyOption| {
        option.name.as_str().to_lowercase() == word.to_lowercase()
    };
    let found = same.or_else(|| options.iter().find(alike));
    found.map(|option| option.id)
}

/// What the words are for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum For {
    /// The cell has these afterwards.
    Having,
    /// It has them no more, or had them before: whatever is not there does no harm.
    Losing,
}

/// Some words in a request, and what they are about.
#[derive(Debug, Clone, Copy)]
pub(super) struct Words<'a> {
    pub(super) property: &'a Property,
    pub(super) words: &'a [String],
    pub(super) why: For,
    pub(super) field: &'static str,
}

fn about(property: &Property, word: &str, field: &'static str, choices: Vec<String>) -> Named {
    Named::Said {
        words: format!("\"{word}\" for \"{}\"", property.name.as_str()),
        field,
        choices,
    }
}

/// The words that a change has for one cell.
#[derive(Debug, Clone, Copy)]
pub(super) struct SaidOf<'a> {
    pub(super) words: Words<'a>,
    pub(super) cell: (PageId, PropertyId),
    /// What the cell has now.
    pub(super) there: &'a BTreeSet<Uuid>,
}

/// Whatever is named in one change, found with one statement for each kind of thing: everybody else in the workspace waits
/// meanwhile, and a change can have ten thousand names in it.
#[derive(Debug, Default)]
pub(super) struct Finder {
    /// By the words of the request.
    people: BTreeMap<String, Uuid>,
    members: BTreeSet<Uuid>,
    tags: Option<NamesOfTags>,
    /// Pages that the caller can open, and that are not in the trash.
    pages: BTreeSet<Uuid>,
    taken: BTreeSet<(PageId, PropertyId, Uuid)>,
}

/// What has to be looked up.
#[derive(Debug, Default)]
struct Wanted {
    people: BTreeMap<&'static str, Vec<(String, SaidPerson)>>,
    members: BTreeSet<Uuid>,
    names_tags: bool,
    /// New tags as well, by the field that has them.
    tags: BTreeMap<&'static str, Vec<TagName>>,
    pages: BTreeSet<Uuid>,
    /// The pages of the cells that get something new.
    cells: BTreeSet<PageId>,
}

impl Wanted {
    fn add(&mut self, said: &SaidOf<'_>) -> Result<(), DbError> {
        let SaidOf { words, cell, there } = said;
        let is_new = |id: &Uuid| words.why == For::Having && !there.contains(id);
        let ids = words.words.iter().filter_map(|word| words.id(word));
        let new: Vec<Uuid> = ids.filter(is_new).collect();
        match words.property.kind {
            PropertyKind::Tags => {
                self.names_tags = true;
                if words.why == For::Having {
                    let names = words.words.iter().filter(|word| words.id(word).is_none());
                    let names = names.map(|word| words.tag(word));
                    let names = names.collect::<Result<Vec<_>, _>>()?;
                    self.tags.entry(words.field).or_default().extend(names);
                }
            }
            PropertyKind::Person => {
                self.members.extend(&new);
                for word in words.words.iter().filter(|word| words.id(word).is_none()) {
                    let Ok(who) = SaidPerson::try_from(word.clone()) else {
                        return Err(words.refused(word, Refusal::NO_NAME));
                    };
                    let people = self.people.entry(words.field).or_default();
                    if people.iter().all(|(there, _)| there != word) {
                        people.push((word.clone(), who));
                    }
                }
            }
            PropertyKind::Relation => self.pages.extend(&new),
            PropertyKind::Select
            | PropertyKind::MultiSelect
            | PropertyKind::Text
            | PropertyKind::Number
            | PropertyKind::Checkbox
            | PropertyKind::Date
            | PropertyKind::Url => return Ok(()),
        }
        if !new.is_empty() {
            self.cells.insert(cell.0);
        }
        Ok(())
    }
}

impl Finder {
    /// Looks up all that these cells are said to have, and makes the tags that are new.
    ///
    /// # Errors
    ///
    /// `bad_request` about the first word that can mean nothing. As for `people_by_words`, and as for making a tag. Otherwise
    /// fails if a query fails.
    pub(super) async fn of(tx: &mut WorkspaceTx, all: &[SaidOf<'_>]) -> Result<Self, DbError> {
        let mut wanted = Wanted::default();
        all.iter().try_for_each(|said| wanted.add(said))?;
        let scope = tx.scope().clone();
        let mut found = Self {
            members: members(tx, &wanted.members).await?,
            taken: taken(tx, &wanted.cells).await?,
            ..Self::default()
        };
        // At most one for each of the fields that can say something: `values`, `add` and so on.
        for (field, people) in wanted.people {
            let (words, people): (Vec<String>, Vec<SaidPerson>) = people.into_iter().unzip();
            let said = (people.as_slice(), PersonSaid::Value(field));
            let ids = people_by_words(tx.conn(), &scope, said).await?;
            let ids = ids.into_iter().map(|person| person.0);
            found.people.extend(words.into_iter().zip(ids));
        }
        let pages: Vec<Uuid> = wanted.pages.into_iter().collect();
        let pages = pages_seen(tx.conn(), &scope, &pages).await?.into_iter();
        found.pages = pages
            .filter(|(_, seen)| *seen == Seen::Live)
            .map(|(id, _)| id)
            .collect();
        if wanted.names_tags {
            let mut tags = NamesOfTags::new(tx, TagsBefore::NotAsked).await?;
            for (field, names) in wanted.tags {
                tags.find_or_make(tx, &names, field).await?;
            }
            found.tags = Some(tags);
        }
        Ok(found)
    }

    /// The things that the words mean.
    ///
    /// # Errors
    ///
    /// `bad_request` about the first word that means nothing which the caller may know of, or may put back here.
    pub(super) fn things(&self, said: &SaidOf<'_>) -> Result<BTreeSet<Uuid>, DbError> {
        let words = &said.words;
        let found = words.words.iter().map(|word| match words.property.kind {
            PropertyKind::Select | PropertyKind::MultiSelect => words.option(word),
            PropertyKind::Tags => self.tags(said, word),
            PropertyKind::Person => match words.id(word) {
                Some(id) => {
                    let is_known = self.members.contains(&id);
                    self.by_id(said, (word, id), is_known, Refusal::NO_MEMBER)
                }
                None => Ok(self.people.get(word).copied().into_iter().collect()),
            },
            PropertyKind::Relation => {
                let id = words.id(word);
                let id = id.ok_or_else(|| words.refused(word, Refusal::NO_SUCH_PAGE))?;
                let is_known = self.pages.contains(&id);
                self.by_id(said, (word, id), is_known, Refusal::NO_SUCH_PAGE)
            }
            PropertyKind::Text
            | PropertyKind::Number
            | PropertyKind::Checkbox
            | PropertyKind::Date
            | PropertyKind::Url => Ok(Vec::new()),
        });
        let found = found.collect::<Result<Vec<_>, _>>()?;
        Ok(found.into_iter().flatten().collect())
    }

    /// Something that is named by its id: whatever the cell has already, what the caller may know of, and what they have taken
    /// out of this cell themselves. Whatever else is refused in the same words, whether it exists or not.
    fn by_id(
        &self,
        said: &SaidOf<'_>,
        (word, id): (&str, Uuid),
        is_known: bool,
        refusal: Refusal,
    ) -> Result<Vec<Uuid>, DbError> {
        let (page, property) = said.cell;
        let may_be_said = said.words.why == For::Losing
            || said.there.contains(&id)
            || is_known
            || self.taken.contains(&(page, property, id));
        if may_be_said {
            Ok(vec![id])
        } else {
            Err(said.words.refused(word, refusal))
        }
    }

    fn tags(&self, said: &SaidOf<'_>, word: &str) -> Result<Vec<Uuid>, DbError> {
        let words = &said.words;
        let Some(tags) = &self.tags else {
            return Ok(Vec::new());
        };
        if let Some(id) = words.id(word) {
            let is_known = tags.has(TagId(id));
            return self.by_id(said, (word, id), is_known, Refusal::NO_TAG_HERE);
        }
        let name = words.tag(word)?;
        let meant = match words.why {
            For::Having => tags.meant_by(&[name]),
            For::Losing => tags.to_take(&[name]),
        };
        Ok(meant.iter().map(|tag| tag.id.0).collect())
    }
}

impl Words<'_> {
    /// The id that a word is, if it is one. A page can be said by its address as well.
    fn id(&self, word: &str) -> Option<Uuid> {
        match self.property.kind {
            PropertyKind::Relation => IdText::IdOrAddress.read(word.trim()),
            PropertyKind::Text
            | PropertyKind::Number
            | PropertyKind::Checkbox
            | PropertyKind::Date
            | PropertyKind::Select
            | PropertyKind::MultiSelect
            | PropertyKind::Tags
            | PropertyKind::Person
            | PropertyKind::Url => IdText::Id.read(word),
        }
    }

    fn refused(&self, word: &str, refusal: Refusal) -> DbError {
        refusal.about(about(self.property, word, self.field, Vec::new()))
    }

    fn tag(&self, word: &str) -> Result<TagName, DbError> {
        let name = TagName::try_from(word.to_owned()).ok();
        name.ok_or_else(|| self.refused(word, Refusal::NO_TAG_NAME))
    }

    /// An option. One that is gone does no harm where it is to go, or was there before.
    fn option(&self, word: &str) -> Result<Vec<Uuid>, DbError> {
        if let Some(option) = option_called(self.property, word) {
            return Ok(vec![option.0]);
        }
        if let Some(gone) = self.id(word).filter(|_| self.why == For::Losing) {
            return Ok(vec![gone]);
        }
        let options = self.property.options.iter().flatten();
        let names = options.map(|it| it.name.as_str().to_owned()).collect();
        Err(Refusal::NO_OPTION.about(about(self.property, word, self.field, names)))
    }
}

/// Those of these people who are in the workspace, for whoever may know that. Everybody knows that they are.
async fn members(tx: &mut WorkspaceTx, ids: &BTreeSet<Uuid>) -> Result<BTreeSet<Uuid>, DbError> {
    let me = tx.scope().user_id().0;
    let others: Vec<Uuid> = ids.iter().copied().filter(|id| *id != me).collect();
    let mut found = BTreeSet::from([me]);
    if !others.is_empty() && tx.scope().knows_members() {
        let there: Vec<Uuid> = sqlx::query_scalar(
            "SELECT user_id FROM memberships WHERE workspace_id = $1 AND user_id = ANY($2)",
        )
        .bind(tx.scope().workspace_id().0)
        .bind(others)
        .fetch_all(tx.conn())
        .await?;
        found.extend(there);
    }
    Ok(found)
}

/// What the caller has taken out of the cells of these pages and may put back, as far as it is still there: somebody who has
/// left the workspace, a page in the trash, and whatever they cannot see any more or never could by themselves.
async fn taken(
    tx: &mut WorkspaceTx,
    pages: &BTreeSet<PageId>,
) -> Result<BTreeSet<(PageId, PropertyId, Uuid)>, DbError> {
    if pages.is_empty() {
        return Ok(BTreeSet::new());
    }
    let pages: Vec<Uuid> = pages.iter().map(|page| page.0).collect();
    let rows: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT t.page_id, t.property_id, t.slot FROM taken_values t
          WHERE t.workspace_id = $1 AND t.page_id = ANY($2) AND t.user_id = $3
            AND ($4 = '00000000-0000-0000-0000-000000000000'::uuid OR t.token_id = $4)
            AND (EXISTS (SELECT 1 FROM pages p WHERE p.workspace_id = $1 AND p.id = t.slot)
                 OR EXISTS (SELECT 1 FROM users u WHERE u.id = t.slot)
                 OR EXISTS (SELECT 1 FROM property_options o
                             WHERE o.workspace_id = $1 AND o.property_id = t.property_id AND o.id = t.slot))",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(pages)
    .bind(tx.scope().user_id().0)
    .bind(super::store::taker(tx.scope()))
    .fetch_all(tx.conn())
    .await?;
    let rows = rows.into_iter();
    Ok(rows
        .map(|(page, property, slot)| (PageId(page), PropertyId(property), slot))
        .collect())
}

/// One option for a select, of the things that somebody has named.
pub(super) fn the_only(things: &BTreeSet<Uuid>) -> Result<Cell, Refusal> {
    let mut things = things.iter();
    match (things.next(), things.next()) {
        (None, _) => Ok(Cell::Empty),
        (Some(id), None) => Ok(Cell::One(*id)),
        (Some(_), Some(_)) => Err(Refusal::ONE_OPTION),
    }
}

#[cfg(test)]
mod tests {
    use zettel_api::{BlockColor, PropertyHome, PropertyId, PropertyOption};

    use super::*;

    #[test]
    fn an_option_is_called_by_its_name_in_any_case_or_by_its_id() {
        let option = |name: &str| PropertyOption {
            id: OptionId::generate(),
            name: name.to_owned().try_into().unwrap(),
            color: BlockColor::Blue,
        };
        let options = vec![option("Doing"), option("Waiting")];
        let [doing, waiting] = [options[0].id, options[1].id];
        let property = Property {
            id: PropertyId::generate(),
            name: "Status".to_owned().try_into().unwrap(),
            kind: PropertyKind::Select,
            options: Some(options),
            relates_to: None,
            home: PropertyHome::Workspace,
            database_id: None,
        };
        for (word, found) in [
            ("Doing", Some(doing)),
            (" doing ", Some(doing)),
            (&waiting.0.to_string(), Some(waiting)),
            ("Done", None),
            (&OptionId::generate().0.to_string(), None),
        ] {
            assert_eq!(option_called(&property, word), found, "{word}");
        }
    }
}
