//! What a filter compares with, by the words in it: options, tags, people and pages.

use std::collections::BTreeSet;

use sqlx::PgConnection;
use sqlx::types::Uuid;
use zettel_api::{IdText, Property, PropertyKind, SaidPerson, TagId, TagName};

use super::row_test::{Subject, Things};
use super::setup::{Reading, Resolver, about, wrong};
use crate::access::{as_reader, person_by_word, readable_cte};
use crate::properties::{knows_all, option_called};
use crate::tags::{known_tags, tags_to_find};
use crate::{DbError, PersonSaid, Refusal};

impl Refusal {
    const UNKNOWN_HERE: Self = wrong("you can see nothing here that is called so");
}

impl Resolver<'_> {
    /// What the words of a test mean.
    pub(super) async fn things(
        &self,
        conn: &mut PgConnection,
        (subject, property): (Subject, Option<&Property>),
        words: &[String],
        how: Reading,
    ) -> Result<Found, DbError> {
        let kind = match subject {
            Subject::Property(_, kind) => kind,
            // The only field that is a thing.
            Subject::Field(_) => PropertyKind::Person,
        };
        match (kind, property) {
            (PropertyKind::Select | PropertyKind::MultiSelect, Some(property)) => {
                options(property, words, how)
            }
            (PropertyKind::Tags, _) => self.tags(conn, words, how).await,
            (PropertyKind::Relation, _) => self.pages(conn, words, how).await,
            (
                PropertyKind::Person
                | PropertyKind::Text
                | PropertyKind::Number
                | PropertyKind::Checkbox
                | PropertyKind::Date
                | PropertyKind::Url
                | PropertyKind::Select
                | PropertyKind::MultiSelect,
                _,
            ) => self.people(conn, words, how).await,
        }
    }

    async fn people(
        &self,
        conn: &mut PgConnection,
        words: &[String],
        how: Reading,
    ) -> Result<Found, DbError> {
        let mut things = Things::default();
        for word in words {
            if word.trim().eq_ignore_ascii_case("me") {
                things.me = true;
            } else if let Some(id) = IdText::Id.read(word) {
                things.ids.insert(id);
            } else if let Reading::Said(field) = how {
                let Ok(who) = SaidPerson::try_from(word.clone()) else {
                    return Err(Refusal::UNKNOWN_HERE.about(about(word, field, Vec::new())));
                };
                let said = PersonSaid::Value(field);
                let id = person_by_word(&mut *conn, self.scope, (&who, said)).await?;
                things.ids.insert(id.0);
            }
        }
        Ok(Found::all(things))
    }

    async fn tags(
        &self,
        conn: &mut PgConnection,
        words: &[String],
        how: Reading,
    ) -> Result<Found, DbError> {
        let (mut ids, mut names) = (BTreeSet::new(), Vec::new());
        for word in words {
            match (IdText::Id.read(word), TagName::try_from(word.clone()), how) {
                (Some(id), _, _) => {
                    ids.insert(id);
                }
                (None, Ok(name), Reading::Said(_)) => names.push(name),
                (None, Err(_), Reading::Said(field)) => {
                    return Err(Refusal::UNKNOWN_HERE.about(about(word, field, Vec::new())));
                }
                (None, _, Reading::Stored) => {}
            }
        }
        if let Reading::Said(field) = how
            && !names.is_empty()
        {
            let found = tags_to_find(&mut *conn, self.scope, (&names, field)).await?;
            ids.extend(found.into_iter().map(|TagId(id)| id));
        }
        let asked: Vec<Uuid> = ids.iter().copied().collect();
        let known = known_tags(conn, self.scope, &asked).await?;
        // Whoever knows every tag sees that one is gone. For everybody else it may be there.
        let hides = known.len() < ids.len() && !knows_all(self.scope);
        self.those_known(ids, |id| known.contains(id), (hides, how))
    }

    async fn pages(
        &self,
        conn: &mut PgConnection,
        words: &[String],
        how: Reading,
    ) -> Result<Found, DbError> {
        let mut ids = BTreeSet::new();
        for word in words {
            match (IdText::IdOrAddress.read(word.trim()), how) {
                (Some(id), _) => {
                    ids.insert(id);
                }
                (None, Reading::Stored) => {}
                (None, Reading::Said(field)) => {
                    return Err(Refusal::UNKNOWN_HERE.about(about(word, field, Vec::new())));
                }
            }
        }
        let sql = concat!(
            readable_cte!(among "SELECT access_list_id FROM pages WHERE workspace_id = $1 AND id = ANY($5)"),
            "SELECT p.id FROM pages p WHERE p.workspace_id = $1 AND p.id = ANY($5)
                AND (p.access_list_id IN (SELECT id FROM readable)) IS TRUE"
        );
        let asked: Vec<Uuid> = ids.iter().copied().collect();
        let known = as_reader::<(Uuid,)>(sql, self.scope).bind(&asked);
        let known = known.fetch_all(conn).await?;
        let known: BTreeSet<Uuid> = known.into_iter().map(|(id,)| id).collect();
        let hides = known.len() < ids.len();
        self.those_known(ids, |id| known.contains(id), (hides, how))
    }

    fn those_known(
        &self,
        ids: BTreeSet<Uuid>,
        is_known: impl Fn(&Uuid) -> bool,
        (hides, how): (bool, Reading),
    ) -> Result<Found, DbError> {
        if let Reading::Said(field) = how
            && let Some(unknown) = ids.iter().find(|id| !is_known(id))
        {
            let named = about(&unknown.to_string(), field, Vec::new());
            return Err(Refusal::UNKNOWN_HERE.about(named));
        }
        let had_some = !ids.is_empty();
        let ids: BTreeSet<Uuid> = ids.into_iter().filter(is_known).collect();
        Ok(Found {
            are_gone: had_some && ids.is_empty() && !hides,
            things: Things { ids, me: false },
            hides,
        })
    }
}

/// What the words of a test mean, as far as it is there.
pub(super) struct Found {
    pub(super) things: Things,
    /// Whether some are left out that the caller does not know.
    pub(super) hides: bool,
    /// Whether none of them is there any more, so that the test asks for nothing.
    pub(super) are_gone: bool,
}

impl Found {
    fn all(things: Things) -> Self {
        Self {
            things,
            hides: false,
            are_gone: false,
        }
    }
}

fn options(property: &Property, words: &[String], how: Reading) -> Result<Found, DbError> {
    let mut ids = BTreeSet::new();
    for word in words {
        match (option_called(property, word), how) {
            (Some(id), _) => {
                ids.insert(id.0);
            }
            (None, Reading::Stored) => {}
            (None, Reading::Said(field)) => {
                let options = property.options.iter().flatten();
                let names = options.map(|it| it.name.as_str().to_owned()).collect();
                return Err(Refusal::UNKNOWN_HERE.about(about(word, field, names)));
            }
        }
    }
    Ok(Found {
        are_gone: !words.is_empty() && ids.is_empty(),
        things: Things { ids, me: false },
        hides: false,
    })
}
