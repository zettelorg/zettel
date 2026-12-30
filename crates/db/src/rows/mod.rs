//! The rows of a database, as one reader may see them: which of them, in what order, and a part at a time.
//!
//! A row is a page whose parent is a database, and nothing about it is stored a second time. Every statement
//! here walks along one index, asks of each page that it finds whether it is a live row of this database that
//! the caller can read, and only then stops at a limit.
