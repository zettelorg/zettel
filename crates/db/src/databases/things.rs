//! What a filter compares with, by the words in it: options, tags, people and pages.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use sqlx::PgConnection;
use sqlx::types::Uuid;
use zettel_api::{IdText, Property, PropertyKind, SaidPerson, TagId, TagName};

use super::row_test::{Subject, Things};
use super::setup::{Reading, Resolver, about, wrong};
use crate::access::{pages_seen, people_by_words};
use crate::properties::option_called;
use crate::public::{Visitor, as_visitor, visited_cte};
use crate::tags::{known_tags, tags_meant};
use crate::{DbError, PersonSaid, Refusal, Scope};

impl Refusal {
    const UNKNOWN_HERE: Self = wrong("you can see nothing here that is called so");
}

/// Whatever setups name beside properties, looked up with one statement for each kind of thing.
#[derive(Debug, Default)]
pub(super) struct KnownThings {
    /// Names of properties, as Postgres compares them.
    pub(super) names: BTreeMap<String, String>,
    people: BTreeMap<String, Uuid>,
    tags: HashSet<Uuid>,
    tags_called: BTreeMap<String, Vec<TagId>>,
    pages: BTreeSet<Uuid>,
}

impl KnownThings {
    pub(super) fn with_names(names: BTreeMap<&str, String>) -> Self {
        let names = names.into_iter();
        Self {
            names: names
                .map(|(name, folded)| (name.to_owned(), folded))
                .collect(),
            ..Self::default()
        }
    }

    /// For somebody with a public link: whatever of it is there, whether or not the link shows it. See
    /// [`Reader::Visitor`](super::setup::Reader).
    pub(super) async fn visited(
        conn: &mut PgConnection,
        visitor: &Visitor,
        wanted: Wanted,
    ) -> Result<Self, DbError> {
        let mut things = Self {
            pages: wanted.pages,
            ..Self::default()
        };
        if !wanted.tags.is_empty() {
            let sql = concat!(
                visited_cte!(),
                " SELECT o.id FROM link JOIN property_options o ON link.has_values AND o.workspace_id = $1 AND o.id = ANY($7)"
            );
            let tags: Vec<Uuid> = wanted.tags.into_iter().collect();
            let found = as_visitor::<(Uuid,)>(sql, visitor).bind(tags);
            let found = found.fetch_all(conn).await?;
            things.tags = found.into_iter().map(|(id,)| id).collect();
        }
        Ok(things)
    }
}

/// What has to be looked up.
#[derive(Debug, Default)]
pub(super) struct Wanted {
    people: BTreeMap<&'static str, BTreeMap<String, SaidPerson>>,
    tags: BTreeSet<Uuid>,
    tags_called: BTreeMap<String, TagName>,
    pages: BTreeSet<Uuid>,
}

/// The kind of thing that a test of this subject names.
fn kind_of(subject: Subject) -> PropertyKind {
    match subject {
        Subject::Property(_, kind) => kind,
        // The only field that is a thing.
        Subject::Field(_) => PropertyKind::Person,
    }
}

impl Wanted {
    pub(super) fn add(&mut self, subject: Subject, words: &[String], how: Reading) {
        for word in words {
            match (kind_of(subject), IdText::Id.read(word), how) {
                (PropertyKind::Tags, Some(id), _) => {
                    self.tags.insert(id);
                }
                (PropertyKind::Tags, None, Reading::Said(_)) => {
                    let name = TagName::try_from(word.clone()).ok();
                    self.tags_called
                        .extend(name.map(|name| (word.clone(), name)));
                }
                (PropertyKind::Relation, _, _) => {
                    self.pages.extend(IdText::IdOrAddress.read(word.trim()));
                }
                (PropertyKind::Person, None, Reading::Said(field)) if !is_me(word) => {
                    let who = SaidPerson::try_from(word.clone()).ok();
                    let people = self.people.entry(field).or_default();
                    people.extend(who.map(|who| (word.clone(), who)));
                }
                _ => {}
            }
        }
    }
}

fn is_me(word: &str) -> bool {
    word.trim().eq_ignore_ascii_case("me")
}

impl Resolver<'_> {
    pub(super) async fn look_up(
        &mut self,
        conn: &mut PgConnection,
        scope: &Scope,
        wanted: Wanted,
    ) -> Result<(), DbError> {
        // One for `filters` and one for `filter_groups`, at most.
        for (field, people) in wanted.people {
            let (words, people): (Vec<String>, Vec<SaidPerson>) = people.into_iter().unzip();
            let said = (people.as_slice(), PersonSaid::Value(field));
            let ids = people_by_words(&mut *conn, scope, said).await?;
            let ids = ids.into_iter().map(|person| person.0);
            self.things.people.extend(words.into_iter().zip(ids));
        }
        let (words, names): (Vec<String>, Vec<TagName>) = wanted.tags_called.into_iter().unzip();
        let called = tags_meant(&mut *conn, scope, &names).await?;
        self.things.tags_called = words.into_iter().zip(called).collect();
        if !wanted.tags.is_empty() {
            let ids: Vec<Uuid> = wanted.tags.into_iter().collect();
            self.things.tags = known_tags(&mut *conn, scope, &ids).await?;
        }
        let pages: Vec<Uuid> = wanted.pages.into_iter().collect();
        let seen = pages_seen(conn, scope, &pages).await?;
        self.things.pages = seen.into_keys().collect();
        Ok(())
    }

    /// What the words of a test mean.
    pub(super) fn meant(
        &self,
        (subject, property): (Subject, Option<&Property>),
        words: &[String],
        how: Reading,
    ) -> Result<Found, DbError> {
        match (kind_of(subject), property) {
            (PropertyKind::Select | PropertyKind::MultiSelect, Some(property)) => {
                options(property, words, how)
            }
            (PropertyKind::Tags, _) => self.tags(words, how),
            (PropertyKind::Relation, _) => self.pages(words, how),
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
            ) => self.people(words, how),
        }
    }

    fn people(&self, words: &[String], how: Reading) -> Result<Found, DbError> {
        let (mut things, mut hides) = (Things::default(), false);
        for word in words {
            let id = IdText::Id.read(word);
            let id = id.or_else(|| self.things.people.get(word).copied());
            match (id, how) {
                _ if is_me(word) => things.me = true,
                // Whoever is told of nobody cannot ask about somebody either, or say an id to see whether it fits.
                (Some(_), Reading::Said(field)) if !self.reader.names_people() => {
                    return Err(Refusal::NO_PEOPLE_BY_NAME.in_field(field).into());
                }
                (Some(_), Reading::Stored) if !self.reader.names_people() => hides = true,
                (Some(id), _) => {
                    things.ids.insert(id);
                }
                (None, Reading::Stored) => {}
                (None, Reading::Said(field)) => return Err(unknown(word, field)),
            }
        }
        Ok(Found {
            things,
            hides,
            are_gone: false,
        })
    }

    fn tags(&self, words: &[String], how: Reading) -> Result<Found, DbError> {
        let mut ids = BTreeSet::new();
        for word in words {
            let called = self.things.tags_called.get(word);
            match (IdText::Id.read(word), called, how) {
                (Some(id), _, _) => {
                    ids.insert(id);
                }
                (None, Some(called), _) if !called.is_empty() => {
                    ids.extend(called.iter().map(|tag| tag.0));
                }
                (None, _, Reading::Said(field)) => return Err(unknown(word, field)),
                (None, _, Reading::Stored) => {}
            }
        }
        let called = self.things.tags_called.values().flatten();
        let called: BTreeSet<Uuid> = called.map(|tag| tag.0).collect();
        let is_known = |id: &Uuid| self.things.tags.contains(id) || called.contains(id);
        // Whoever knows every tag sees that one is gone. For everybody else it may be there.
        let hides = !ids.iter().all(is_known) && !self.reader.knows_all();
        those_known(ids, is_known, (hides, how))
    }

    fn pages(&self, words: &[String], how: Reading) -> Result<Found, DbError> {
        let mut ids = BTreeSet::new();
        for word in words {
            match (IdText::IdOrAddress.read(word.trim()), how) {
                (Some(id), _) => {
                    ids.insert(id);
                }
                (None, Reading::Stored) => {}
                (None, Reading::Said(field)) => return Err(unknown(word, field)),
            }
        }
        let is_known = |id: &Uuid| self.things.pages.contains(id);
        let hides = !ids.iter().all(is_known);
        those_known(ids, is_known, (hides, how))
    }
}

fn unknown(word: &str, field: &'static str) -> DbError {
    Refusal::UNKNOWN_HERE.about(about(word, field, Vec::new()))
}

fn those_known(
    ids: BTreeSet<Uuid>,
    is_known: impl Fn(&Uuid) -> bool,
    (hides, how): (bool, Reading),
) -> Result<Found, DbError> {
    if let Reading::Said(field) = how
        && let Some(id) = ids.iter().find(|id| !is_known(id))
    {
        return Err(unknown(&id.to_string(), field));
    }
    let had_some = !ids.is_empty();
    let ids: BTreeSet<Uuid> = ids.into_iter().filter(is_known).collect();
    Ok(Found {
        are_gone: had_some && ids.is_empty() && !hides,
        things: Things { ids, me: false },
        hides,
    })
}

/// What the words of a test mean, as far as it is there.
pub(super) struct Found {
    pub(super) things: Things,
    /// Whether some are left out that the caller does not know.
    pub(super) hides: bool,
    /// Whether none of them is there any more, so that the test asks for nothing.
    pub(super) are_gone: bool,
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
