//! Statements put together from literal parts, for a filter whose length only the caller knows.
//!
//! sqlx takes a literal as a statement and nothing else, which is what keeps values out of SQL. This is
//! the one place that puts the check aside, and it keeps the promise itself: only literals become part
//! of the text, and a value becomes `$n`.
//!
//! The module is public so that it is not dead code while nobody calls it. Outside this crate it is of no
//! use, because only this crate has a connection.

use sqlx::postgres::{PgArguments, Postgres};
use sqlx::query::Query;
use sqlx::{Arguments as _, AssertSqlSafe, Encode, Execute, Type};

use crate::DbError;

/// A statement that is being written.
#[derive(Debug)]
pub struct SqlWriter {
    text: String,
    /// The values so far, or why one of them could not be encoded.
    values: Result<PgArguments, sqlx::error::BoxDynError>,
}

impl SqlWriter {
    /// Begins with a literal, or with a query whose first values are bound already, such as one from
    /// `as_reader`. The numbering of the values goes on after those.
    #[must_use]
    pub fn new(mut start: impl Execute<'static, Postgres>) -> Self {
        Self {
            values: start.take_arguments().map(Option::unwrap_or_default),
            text: start.sql().as_str().to_owned(),
        }
    }

    /// Adds SQL as it is. Put a space where one is needed.
    pub fn push(&mut self, sql: &'static str) -> &mut Self {
        self.text.push_str(sql);
        self
    }

    /// Adds `$n` for the next free `n`, and has Postgres put `value` there.
    pub fn bind<T>(&mut self, value: T) -> &mut Self
    where
        T: Encode<'static, Postgres> + Type<Postgres>,
    {
        if let Ok(values) = &mut self.values {
            match values.add(value) {
                Ok(()) => self.text.push_str(&format!("${}", values.len())),
                Err(error) => self.values = Err(error),
            }
        }
        self
    }

    /// The statement with its values.
    ///
    /// # Errors
    ///
    /// Fails if a value could not be encoded.
    pub fn into_query(self) -> Result<Query<'static, Postgres, PgArguments>, DbError> {
        let values = self
            .values
            .map_err(|error| DbError::Internal(anyhow::Error::from_boxed(error)))?;
        Ok(sqlx::query_with(AssertSqlSafe(self.text), values))
    }
}

#[cfg(test)]
#[path = "sql_tests.rs"]
mod tests;
