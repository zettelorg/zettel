//! What a view shows, or a search for rows, with everything in it found: from what a request says, or from what is stored.
//!
//! A request that names what is not there is refused. What is stored was fine once: whatever of it is gone since is left out,
//! and so is what its reader does not know.

use sqlx::PgConnection;
use zettel_api::{
    ApiErrorCode, Direction, FilterGroup, GroupKey, MAX_FILTERS, Pixels, Property, PropertyId,
    PropertyKind, PropertyOrNone, PropertyRef, RowField, RowGroup, RowSort, RowSubject, RowTest,
    SaidSetup, ShownColumn, ViewLayout, ViewSetup,
};

use super::row_test::{
    Compared, Operand, Subject, Test, Tests, compared, groups_rows, is_sorted_by,
};
use crate::properties::KnownProperties;
use crate::{DbError, Named, Refusal, Scope};

pub(super) const fn wrong(message: &'static str) -> Refusal {
    Refusal::new(ApiErrorCode::BadRequest, message)
}

impl Refusal {
    const ONE_SUBJECT: Self = wrong("say what it is about, with one of `property` and `field`");
    const NOT_SORTED_BY: Self = wrong(
        "rows are not sorted by it: it has no order that people agree on. Sort by a text, a number, a date, a checkbox, a \
         select or an address",
    );
    const NOT_GROUPED_BY: Self = wrong(
        "rows are in groups by a `select`, a `person` or a `checkbox`, and this is another kind",
    );
    const NO_DATE: Self = wrong("a calendar shows rows by a `date`, and this is another kind");
    const BOARD_NEEDS_GROUPS: Self =
        wrong("a board needs `group_by`: a select, a person or a checkbox").in_field("group_by");
    const CALENDAR_NEEDS_DATE: Self =
        wrong("a calendar needs `date_property`: a date").in_field("date_property");
    const TOO_MANY_TESTS: Self =
        wrong("there are at most 50 filters, those in groups counted").in_field("filters");
}

/// A setup with everything in it found.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Resolved {
    pub(crate) layout: ViewLayout,
    pub(crate) group_by: Option<(PropertyId, PropertyKind)>,
    pub(crate) date_property: Option<PropertyId>,
    pub(crate) tests: Tests,
    pub(crate) groups: Vec<Tests>,
    pub(crate) sorts: Vec<(Subject, Direction)>,
    pub(crate) columns: Vec<(PropertyId, Option<Pixels>)>,
    pub(crate) folded: Vec<GroupKey>,
    /// Whether something is left out that its reader does not know.
    pub(crate) in_part: bool,
}

impl Resolved {
    /// As it is stored and shown, with ids.
    pub(crate) fn said(&self) -> ViewSetup {
        let tests = |tests: &Tests| tests.tests.iter().map(Test::said).collect::<Vec<_>>();
        let groups = self.groups.iter().map(|group| FilterGroup {
            fits: group.fits,
            filters: tests(group),
        });
        let sorts = self.sorts.iter().map(|(subject, direction)| {
            let (property, field) = subject.said();
            RowSort {
                property,
                field,
                direction: *direction,
            }
        });
        let columns = self.columns.iter().map(|(id, width)| ShownColumn {
            property: (*id).into(),
            width: *width,
        });
        ViewSetup {
            layout: self.layout,
            group_by: self.group_by.map(|(id, _)| id),
            date_property: self.date_property,
            fits: self.tests.fits,
            filters: tests(&self.tests),
            filter_groups: groups.collect(),
            sorts: sorts.collect(),
            columns: columns.collect(),
            folded: self.folded.clone(),
        }
    }

    /// Every test, those in groups too.
    pub(crate) fn all_tests(&self) -> impl Iterator<Item = &Test> {
        let inside = self.groups.iter().flat_map(|group| &group.tests);
        self.tests.tests.iter().chain(inside)
    }
}

/// How somebody hears about what is not there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reading {
    /// It is a request, and is refused in this field.
    Said(&'static str),
    /// It was stored, and is left out.
    Stored,
}

/// Finds what a setup names, among the columns of its database, for one caller.
pub(crate) struct Resolver<'a> {
    pub(super) scope: &'a Scope,
    columns: &'a KnownProperties,
}

pub(super) fn about(word: &str, field: &'static str, choices: Vec<String>) -> Named {
    Named::Said {
        words: format!("\"{word}\""),
        field,
        choices,
    }
}

impl<'a> Resolver<'a> {
    pub(crate) fn new(scope: &'a Scope, columns: &'a KnownProperties) -> Self {
        Self { scope, columns }
    }

    /// `base` with whatever a request says in the place of what it has. What is not said is kept as it is, and what is said
    /// is found, or refused.
    pub(crate) async fn said(
        &self,
        conn: &mut PgConnection,
        base: Resolved,
        said: &SaidSetup,
    ) -> Result<Resolved, DbError> {
        let mut now = Resolved {
            layout: said.layout.unwrap_or(base.layout),
            ..base
        };
        if let Some(property) = &said.group_by {
            now.group_by = match self.one(conn, property, "group_by").await? {
                None => None,
                Some(found) if groups_rows(found.kind) => Some((found.id, found.kind)),
                Some(found) => {
                    let named = about(found.name.as_str(), "group_by", Vec::new());
                    return Err(Refusal::NOT_GROUPED_BY.about(named));
                }
            };
        }
        if let Some(property) = &said.date_property {
            now.date_property = match self.one(conn, property, "date_property").await? {
                None => None,
                Some(found) if found.kind == PropertyKind::Date => Some(found.id),
                Some(found) => {
                    let named = about(found.name.as_str(), "date_property", Vec::new());
                    return Err(Refusal::NO_DATE.about(named));
                }
            };
        }
        now.tests.fits = said.fits.unwrap_or(now.tests.fits);
        if let Some(filters) = &said.filters {
            let how = Reading::Said("filters");
            now.tests.tests = self.tests(conn, filters, how).await?.0;
        }
        if let Some(groups) = &said.filter_groups {
            now.groups = self
                .groups(conn, groups, Reading::Said("filter_groups"))
                .await?
                .0;
        }
        if now.all_tests().count() > MAX_FILTERS {
            return Err(Refusal::TOO_MANY_TESTS.into());
        }
        if let Some(sorts) = &said.sorts {
            now.sorts = self.sorts(conn, sorts, Reading::Said("sorts")).await?;
        }
        if let Some(columns) = &said.columns {
            now.columns = self.shown(conn, columns, Reading::Said("columns")).await?;
        }
        if let Some(folded) = &said.folded {
            now.folded.clone_from(folded);
        }
        match now.layout {
            ViewLayout::Board if now.group_by.is_none() => Err(Refusal::BOARD_NEEDS_GROUPS.into()),
            ViewLayout::Calendar if now.date_property.is_none() => {
                Err(Refusal::CALENDAR_NEEDS_DATE.into())
            }
            ViewLayout::Table | ViewLayout::Board | ViewLayout::Calendar => Ok(now),
        }
    }

    /// What is stored, without whatever of it is gone or unknown to the caller.
    pub(crate) async fn stored(
        &self,
        conn: &mut PgConnection,
        setup: &ViewSetup,
    ) -> Result<Resolved, DbError> {
        let how = Reading::Stored;
        let (tests, hides) = self.tests(conn, &setup.filters, how).await?;
        let (groups, hides_too) = self.groups(conn, &setup.filter_groups, how).await?;
        let group_by = setup.group_by.and_then(|id| self.columns.get(id));
        let date = setup.date_property.and_then(|id| self.columns.get(id));
        let is_there = |key: &GroupKey| match key.group() {
            RowGroup::None | RowGroup::Ticked | RowGroup::Unticked => true,
            RowGroup::Thing(id) => group_by.is_some_and(|property| match &property.options {
                Some(options) => options.iter().any(|option| option.id.0 == id),
                None => property.kind == PropertyKind::Person,
            }),
        };
        Ok(Resolved {
            layout: setup.layout,
            group_by: group_by.map(|property| (property.id, property.kind)),
            date_property: date.map(|property| property.id),
            tests: Tests {
                fits: setup.fits,
                tests,
            },
            groups,
            sorts: self.sorts(conn, &setup.sorts, how).await?,
            columns: self.shown(conn, &setup.columns, how).await?,
            folded: setup.folded.iter().copied().filter(is_there).collect(),
            in_part: hides || hides_too,
        })
    }

    /// The property that is meant, or none if none is wanted.
    async fn one(
        &self,
        conn: &mut PgConnection,
        property: &PropertyOrNone,
        field: &'static str,
    ) -> Result<Option<&'a Property>, DbError> {
        let Some(property) = property.property() else {
            return Ok(None);
        };
        self.property(conn, property, Reading::Said(field)).await
    }

    async fn property(
        &self,
        conn: &mut PgConnection,
        property: &PropertyRef,
        how: Reading,
    ) -> Result<Option<&'a Property>, DbError> {
        // Whatever is stored names it by its id, and a request does as often.
        if let Some(found) = property.id().and_then(|id| self.columns.get(id)) {
            return Ok(Some(found));
        }
        match how {
            Reading::Stored => Ok(None),
            Reading::Said(field) => {
                let found = self.columns.meant_by(conn, &[(property, field)]).await?;
                Ok(found.first().copied())
            }
        }
    }

    async fn subject(
        &self,
        conn: &mut PgConnection,
        (property, field): (Option<&PropertyRef>, Option<RowField>),
        how: Reading,
    ) -> Result<Option<(Subject, Option<&'a Property>)>, DbError> {
        let subject = match (RowSubject::read(property, field), how) {
            (Some(subject), _) => subject,
            (None, Reading::Stored) => return Ok(None),
            (None, Reading::Said(field)) => {
                return Err(Refusal::ONE_SUBJECT.in_field(field).into());
            }
        };
        Ok(match subject {
            RowSubject::Field(field) => Some((Subject::Field(field), None)),
            RowSubject::Property(property) => {
                let found = self.property(conn, &property, how).await?;
                found.map(|it| (Subject::Property(it.id, it.kind), Some(it)))
            }
        })
    }

    async fn groups(
        &self,
        conn: &mut PgConnection,
        groups: &[FilterGroup],
        how: Reading,
    ) -> Result<(Vec<Tests>, bool), DbError> {
        let (mut all, mut hides) = (Vec::new(), false);
        for group in groups {
            let (tests, hides_some) = self.tests(conn, &group.filters, how).await?;
            hides |= hides_some;
            // Without a test it asks for nothing.
            if !tests.is_empty() {
                all.push(Tests {
                    fits: group.fits,
                    tests,
                });
            }
        }
        Ok((all, hides))
    }

    /// The tests, and whether something in one of them is left out that the caller does not know.
    async fn tests(
        &self,
        conn: &mut PgConnection,
        tests: &[RowTest],
        how: Reading,
    ) -> Result<(Vec<Test>, bool), DbError> {
        let (mut found, mut hides) = (Vec::new(), false);
        for test in tests {
            let subject = (test.property.as_ref(), test.field);
            let Some((subject, property)) = self.subject(conn, subject, how).await? else {
                continue;
            };
            let value = test.value.as_ref();
            let compared = compared(subject, test.is, value);
            let with = match (compared, how) {
                (Ok(Compared::With(with)), _) => with,
                (Ok(Compared::WithThings(words)), _) => {
                    let named = self.things(conn, (subject, property), words, how).await?;
                    hides |= named.hides;
                    if named.are_gone {
                        continue;
                    }
                    Operand::Things(named.things)
                }
                (Err(_), Reading::Stored) => continue,
                (Err(refusal), Reading::Said(field)) => {
                    let word = property.map_or("field", |property| property.name.as_str());
                    return Err(refusal.about(about(word, field, Vec::new())));
                }
            };
            found.push(Test {
                subject,
                is: test.is,
                with,
            });
        }
        Ok((found, hides))
    }

    async fn sorts(
        &self,
        conn: &mut PgConnection,
        sorts: &[RowSort],
        how: Reading,
    ) -> Result<Vec<(Subject, Direction)>, DbError> {
        let mut found = Vec::new();
        for sort in sorts {
            let subject = (sort.property.as_ref(), sort.field);
            let Some((subject, property)) = self.subject(conn, subject, how).await? else {
                continue;
            };
            match (is_sorted_by(subject), how) {
                (true, _) => found.push((subject, sort.direction)),
                (false, Reading::Stored) => {}
                (false, Reading::Said(field)) => {
                    let word = property.map_or("created_by", |property| property.name.as_str());
                    return Err(Refusal::NOT_SORTED_BY.about(about(word, field, Vec::new())));
                }
            }
        }
        Ok(found)
    }

    /// Each column once.
    async fn shown(
        &self,
        conn: &mut PgConnection,
        columns: &[ShownColumn],
        how: Reading,
    ) -> Result<Vec<(PropertyId, Option<Pixels>)>, DbError> {
        let mut found: Vec<(PropertyId, Option<Pixels>)> = Vec::new();
        for column in columns {
            let property = self.property(conn, &column.property, how).await?;
            if let Some(property) = property
                && found.iter().all(|(id, _)| *id != property.id)
            {
                found.push((property.id, column.width));
            }
        }
        Ok(found)
    }
}
