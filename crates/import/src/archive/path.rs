//! Validated names inside an archive.

use std::fmt;
use std::sync::Arc;

/// Longest accepted entry name, in bytes.
const MAX_PATH_BYTES: usize = 4096;

/// The normalised name of a file inside the archive: relative, `/`-separated, and free of `.`,
/// `..` and empty components.
///
/// It is a lookup key and is never meant to become a path on disk. Clones share the text.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EntryPath(Arc<str>);

/// Why a name is not a valid [`EntryPath`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, thiserror::Error)]
pub enum PathProblem {
    /// Nothing is left once `.` components are removed.
    #[error("the name is empty")]
    Empty,
    /// It starts at a filesystem root or a drive letter.
    #[error("the name is absolute")]
    Absolute,
    /// It has a `..` component.
    #[error("the name leaves its directory")]
    Traversal,
    /// It has two separators in a row.
    #[error("the name has an empty component")]
    EmptyComponent,
    /// It has a backslash, which some tools read as a separator and others do not.
    #[error("the name contains a backslash")]
    Backslash,
    /// It has a NUL byte.
    #[error("the name contains a NUL byte")]
    Nul,
    /// It is longer than 4096 bytes.
    #[error("the name is too long")]
    TooLong,
}

impl EntryPath {
    /// Validates and normalises a name. `./a/b` becomes `a/b`; anything ambiguous is refused.
    ///
    /// # Errors
    /// The [`PathProblem`] that makes the name unusable.
    pub fn parse(name: &str) -> Result<Self, PathProblem> {
        check_text(name)?;
        let mut parts = Vec::new();
        for part in name.split('/') {
            match part {
                "" => return Err(PathProblem::EmptyComponent),
                "." => {}
                ".." => return Err(PathProblem::Traversal),
                part => parts.push(part),
            }
        }
        if parts.is_empty() {
            return Err(PathProblem::Empty);
        }
        Ok(Self(parts.join("/").into()))
    }

    /// The name as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The last component.
    #[must_use]
    pub fn file_name(&self) -> &str {
        self.0.rsplit('/').next().unwrap_or(&self.0)
    }

    /// The directory holding this file.
    pub(crate) fn directory(&self) -> EntryDir {
        EntryDir(self.0.rsplit_once('/').map(|(dir, _)| dir.into()))
    }
}

impl fmt::Display for EntryPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The checks that look at the whole name rather than at its components.
fn check_text(name: &str) -> Result<(), PathProblem> {
    let bytes = name.as_bytes();
    if bytes.is_empty() {
        return Err(PathProblem::Empty);
    }
    if bytes.len() > MAX_PATH_BYTES {
        return Err(PathProblem::TooLong);
    }
    if bytes.contains(&0) {
        return Err(PathProblem::Nul);
    }
    if bytes.contains(&b'\\') {
        return Err(PathProblem::Backslash);
    }
    // "Q: What.md" is a question.
    let has_drive = matches!(bytes, [letter, b':', b'/', ..] if letter.is_ascii_alphabetic());
    if has_drive || bytes.starts_with(b"/") {
        return Err(PathProblem::Absolute);
    }
    Ok(())
}

/// A directory inside the archive; `None` is the top level.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct EntryDir(Option<Arc<str>>);

impl EntryDir {
    /// The file `name` in this directory.
    pub(crate) fn file(&self, name: &str) -> Result<EntryPath, PathProblem> {
        // Checked before joining, or `/etc` would turn into the harmless-looking `dir//etc`.
        check_text(name)?;
        match &self.0 {
            Some(dir) => EntryPath::parse(&format!("{dir}/{name}")),
            None => EntryPath::parse(name),
        }
    }

    /// The directory `name` in this directory.
    pub(crate) fn child(&self, name: &str) -> Result<Self, PathProblem> {
        self.file(name).map(|path| Self(Some(path.0)))
    }

    /// Follows a relative link from a file in this directory. Unlike an entry name, a link may
    /// climb with `..`, but never above the top level.
    pub(crate) fn follow(&self, link: &str) -> Option<EntryPath> {
        let mut parts: Vec<&str> = match &self.0 {
            Some(dir) => dir.split('/').collect(),
            None => Vec::new(),
        };
        for part in link.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    parts.pop()?;
                }
                part => parts.push(part),
            }
        }
        EntryPath::parse(&parts.join("/")).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_normalised_or_refused() {
        let ok = |name: &str| EntryPath::parse(name).map(|path| path.as_str().to_owned());
        assert_eq!(ok("a/b.html").as_deref(), Ok("a/b.html"));
        assert_eq!(ok("./a/./b").as_deref(), Ok("a/b"));
        assert_eq!(ok("a..b/...").as_deref(), Ok("a..b/..."));
        assert_eq!(ok(""), Err(PathProblem::Empty));
        assert_eq!(ok("."), Err(PathProblem::Empty));
        assert_eq!(ok("/etc/passwd"), Err(PathProblem::Absolute));
        assert_eq!(ok("C:/x"), Err(PathProblem::Absolute));
        assert_eq!(ok("Q: What.md").as_deref(), Ok("Q: What.md"));
        assert_eq!(ok("a/../b"), Err(PathProblem::Traversal));
        assert_eq!(ok("a//b"), Err(PathProblem::EmptyComponent));
        assert_eq!(ok("..\\x"), Err(PathProblem::Backslash));
        assert_eq!(ok("a\0b"), Err(PathProblem::Nul));
        assert_eq!(ok(&"a".repeat(4097)), Err(PathProblem::TooLong));
    }

    #[test]
    fn links_climb_but_not_out() {
        let dir = EntryDir::default().child("a").unwrap().child("b").unwrap();
        let follow = |link: &str| dir.follow(link).map(|path| path.as_str().to_owned());
        assert_eq!(follow("c.html").as_deref(), Some("a/b/c.html"));
        assert_eq!(follow("../c.html").as_deref(), Some("a/c.html"));
        assert_eq!(follow("../../c.html").as_deref(), Some("c.html"));
        assert_eq!(follow("../../../c.html"), None);
        assert_eq!(follow("sub/").as_deref(), Some("a/b/sub"));
        assert_eq!(follow("../.."), None);
    }
}
