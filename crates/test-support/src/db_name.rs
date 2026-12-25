//! Database names that are safe to splice into DDL.
//!
//! `CREATE DATABASE` and `DROP DATABASE` cannot take bind parameters, so the
//! name is formatted into the statement. Restricting it to `[a-z0-9_]` makes
//! that safe by construction instead of by careful quoting.

use std::fmt;
use std::hash::{BuildHasher as _, RandomState};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

/// A Postgres database name made only of `[a-z0-9_]`, starting with a letter,
/// at most 63 bytes (Postgres' identifier limit).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DbName(String);

impl DbName {
    /// Validates `name`, or returns `None`.
    #[must_use]
    pub fn new(name: &str) -> Option<Self> {
        let starts_with_letter = name.chars().next().is_some_and(|c| c.is_ascii_lowercase());
        let allowed = name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        (starts_with_letter && allowed && name.len() <= 63).then(|| Self(name.to_owned()))
    }

    /// A fresh `test_<pid>_<random>` name. Unique within this process (a
    /// counter), across concurrent processes (the pid) and across runs sharing
    /// one external server (a per-process random seed mixed with the clock).
    #[must_use]
    pub fn unique_test_name() -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let salt = RandomState::new().hash_one((pid, n, SystemTime::now()));
        Self(format!("test_{pid}_{salt:016x}"))
    }

    /// The validated name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for DbName {
    /// Double-quoted, ready for DDL. The charset rules out any `"` to escape.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "\"{}\"", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_safe_identifiers() {
        assert!(DbName::new("zettel_template").is_some());
        assert!(DbName::new("").is_none());
        assert!(DbName::new("1abc").is_none());
        assert!(DbName::new("Abc").is_none());
        assert!(DbName::new("a\"; DROP DATABASE x; --").is_none());
        assert!(DbName::new(&"a".repeat(64)).is_none());
    }

    #[test]
    fn unique_names_are_valid_and_distinct() {
        let a = DbName::unique_test_name();
        let b = DbName::unique_test_name();
        assert_ne!(a, b);
        assert!(DbName::new(a.as_str()).is_some(), "{a}");
        assert_eq!(a.to_string(), format!("\"{}\"", a.as_str()));
    }
}
