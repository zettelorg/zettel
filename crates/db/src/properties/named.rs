//! Whatever a value names, found by the words of a request: options and tags by name, people by who they are, pages by their
//! ids. An id is taken as it is only if the caller may know of what it stands for, or if the cell has it already.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::types::Uuid;
use zettel_api::{
    ApiErrorCode, IdText, OptionId, Property, PropertyKind, SaidPerson, TagId, TagName,
};

use super::cell::Cell;
use crate::access::{as_reader, person_by_word, readable_cte};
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

/// Finds what is named in one change, however often the same is named.
#[derive(Debug, Default)]
pub(super) struct Finder {
    people: BTreeMap<String, Uuid>,
    tags: Option<NamesOfTags>,
    /// Pages that the caller can see, and others.
    pages: BTreeMap<Uuid, bool>,
}

impl Finder {
    /// The things that the words mean. `there` are those that the cell has now.
    pub(super) async fn things(
        &mut self,
        tx: &mut WorkspaceTx,
        words: Words<'_>,
        there: &BTreeSet<Uuid>,
    ) -> Result<BTreeSet<Uuid>, DbError> {
        match words.property.kind {
            PropertyKind::Select | PropertyKind::MultiSelect => options(words),
            PropertyKind::Tags => self.tags(tx, words).await,
            PropertyKind::Person => self.people(tx, words, there).await,
            PropertyKind::Relation => self.pages(tx, words, there).await,
            PropertyKind::Text
            | PropertyKind::Number
            | PropertyKind::Checkbox
            | PropertyKind::Date
            | PropertyKind::Url => Ok(BTreeSet::new()),
        }
    }

    async fn tags(
        &mut self,
        tx: &mut WorkspaceTx,
        words: Words<'_>,
    ) -> Result<BTreeSet<Uuid>, DbError> {
        let Words { why, field, .. } = words;
        let known = match &mut self.tags {
            Some(known) => known,
            none => none.insert(NamesOfTags::new(tx, TagsBefore::NotAsked).await?),
        };
        let (mut found, mut names) = (BTreeSet::new(), Vec::new());
        for word in words.words {
            let id = IdText::Id.read(word).map(TagId);
            if let Some(id) = id.filter(|id| known.has(*id)) {
                found.insert(id.0);
                continue;
            }
            let Ok(name) = TagName::try_from(word.clone()) else {
                let named = about(words.property, word, field, Vec::new());
                return Err(Refusal::NO_TAG_NAME.about(named));
            };
            names.push(name);
        }
        let tags = match why {
            For::Having => known.find_or_make(tx, &names, field).await?,
            For::Losing => known.to_take(&names),
        };
        found.extend(tags.iter().map(|tag| tag.id.0));
        Ok(found)
    }

    async fn people(
        &mut self,
        tx: &mut WorkspaceTx,
        words: Words<'_>,
        there: &BTreeSet<Uuid>,
    ) -> Result<BTreeSet<Uuid>, DbError> {
        let mut found = BTreeSet::new();
        for word in words.words {
            if let Some(id) = IdText::Id.read(word) {
                if !there.contains(&id) && words.why == For::Having && !is_member(tx, id).await? {
                    let named = about(words.property, word, words.field, Vec::new());
                    return Err(Refusal::NO_MEMBER.about(named));
                }
                found.insert(id);
                continue;
            }
            if let Some(id) = self.people.get(word) {
                found.insert(*id);
                continue;
            }
            let Ok(who) = SaidPerson::try_from(word.clone()) else {
                let named = about(words.property, word, words.field, Vec::new());
                return Err(Refusal::NO_NAME.about(named));
            };
            let scope = tx.scope().clone();
            let said = PersonSaid::Value(words.field);
            let id = person_by_word(tx.conn(), &scope, (&who, said)).await?;
            self.people.insert(word.clone(), id.0);
            found.insert(id.0);
        }
        Ok(found)
    }

    async fn pages(
        &mut self,
        tx: &mut WorkspaceTx,
        words: Words<'_>,
        there: &BTreeSet<Uuid>,
    ) -> Result<BTreeSet<Uuid>, DbError> {
        let refused = |word: &str| {
            let named = about(words.property, word, words.field, Vec::new());
            Refusal::NO_SUCH_PAGE.about(named)
        };
        let ids = words.words.iter().map(|word| {
            let id = IdText::IdOrAddress.read(word.trim());
            id.map(|id| (word, id)).ok_or_else(|| refused(word))
        });
        let ids: Vec<(&String, Uuid)> = ids.collect::<Result<_, _>>()?;
        if words.why == For::Having {
            let is_new = |id: &Uuid| !there.contains(id) && !self.pages.contains_key(id);
            let new: Vec<Uuid> = ids.iter().map(|(_, id)| *id).filter(is_new).collect();
            if !new.is_empty() {
                let seen = live_pages(tx, &new).await?;
                self.pages
                    .extend(new.iter().map(|id| (*id, seen.contains(id))));
            }
            for (word, id) in &ids {
                if !there.contains(id) && self.pages.get(id) != Some(&true) {
                    return Err(refused(word));
                }
            }
        }
        Ok(ids.into_iter().map(|(_, id)| id).collect())
    }
}

fn options(words: Words<'_>) -> Result<BTreeSet<Uuid>, DbError> {
    let property = words.property;
    let found = words.words.iter().map(|word| {
        let option = option_called(property, word);
        option.map(|id| id.0).ok_or_else(|| {
            let options = property.options.iter().flatten();
            let names = options.map(|it| it.name.as_str().to_owned()).collect();
            Refusal::NO_OPTION.about(about(property, word, words.field, names))
        })
    });
    found.collect()
}

/// Whether somebody with this id is in the workspace, for whoever may know that. Everybody knows that they are.
async fn is_member(tx: &mut WorkspaceTx, id: Uuid) -> Result<bool, DbError> {
    if id == tx.scope().user_id().0 {
        return Ok(true);
    }
    if !tx.scope().knows_members() {
        return Ok(false);
    }
    let found = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM memberships WHERE workspace_id = $1 AND user_id = $2)",
    );
    let found = found.bind(tx.scope().workspace_id().0).bind(id);
    Ok(found.fetch_one(tx.conn()).await?)
}

/// Those of these pages that the caller can see and that are not in the trash.
async fn live_pages(tx: &mut WorkspaceTx, ids: &[Uuid]) -> Result<BTreeSet<Uuid>, DbError> {
    let sql = concat!(
        readable_cte!(among "SELECT access_list_id FROM pages WHERE workspace_id = $1 AND id = ANY($5)"),
        "SELECT p.id FROM pages p
          WHERE p.workspace_id = $1 AND p.id = ANY($5) AND p.trashed_at IS NULL
            AND (p.access_list_id IN (SELECT id FROM readable)) IS TRUE"
    );
    let scope = tx.scope().clone();
    let found = as_reader::<(Uuid,)>(sql, &scope).bind(ids);
    let found = found.fetch_all(tx.conn()).await?;
    Ok(found.into_iter().map(|(id,)| id).collect())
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
