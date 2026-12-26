//! All operations of a document.

use utoipa::openapi::OpenApi;

use crate::not_yet::NOT_YET;
use crate::operation::{Method, Operation};
use crate::problem::Problems;
use crate::read::{Reading, read};
use crate::schema::Schemas;

/// Every route of a document that a program can have a use for, sorted by path and method, and the types
/// they mention.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalog {
    operations: Vec<Operation>,
    schemas: Schemas,
}

impl Catalog {
    /// Reads every route, except those that only the server of a sign-in provider calls.
    ///
    /// # Errors
    ///
    /// If a route cannot be described completely or breaks a rule. The error has all of them.
    pub fn read(document: &OpenApi) -> Result<Self, Problems> {
        let Reading {
            operations,
            schemas,
            mut problems,
        } = read(document);
        problems.retain(|problem| {
            let mut listed = NOT_YET.iter();
            !listed.any(|entry| entry.excuses(&problem.about, &problem.broken))
        });
        if problems.is_empty() {
            Ok(Self {
                operations,
                schemas,
            })
        } else {
            Err(Problems(problems))
        }
    }

    #[must_use]
    pub fn operations(&self) -> &[Operation] {
        &self.operations
    }

    #[must_use]
    pub fn schemas(&self) -> &Schemas {
        &self.schemas
    }

    #[must_use]
    pub fn find(&self, id: &str) -> Option<&Operation> {
        self.operations.iter().find(|it| it.id.as_str() == id)
    }

    /// The operation behind the path that axum matched.
    #[must_use]
    pub fn at(&self, method: &Method, matched_path: &str) -> Option<&Operation> {
        let mut operations = self.operations.iter();
        operations.find(|it| it.method == *method && it.path.as_str() == matched_path)
    }
}

/// The routes that are still listed as being from before the rules, though they keep them now or are
/// gone.
#[must_use]
pub fn outdated(document: &OpenApi) -> Vec<&'static str> {
    let problems = read(document).problems;
    NOT_YET
        .iter()
        .filter(|entry| {
            let mut problems = problems.iter();
            !problems.any(|problem| entry.excuses(&problem.about, &problem.broken))
        })
        .map(|entry| entry.route)
        .collect()
}
