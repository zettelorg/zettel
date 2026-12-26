//! The committed data files.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result};
use serde::Deserialize;

const PAGES: &str = include_str!("../data/pages.toml");
const QUERIES: &str = include_str!("../data/queries.toml");
const INDEPENDENT: &str = include_str!("../data/queries-independent.toml");
const MORE_PAGES: &str = include_str!("../data/pages-notes.toml");
const NOTES: &str = include_str!("../data/queries-notes.toml");
const TOPICS: &str = include_str!("../data/topics.toml");
const WORDS: &str = include_str!("../data/words-en.txt");
const FUNCTION_WORDS: &str = include_str!("../data/words-function.txt");

/// A hand-written page.
#[derive(Debug, Clone, Deserialize)]
pub struct WrittenPage {
    pub id: String,
    pub title: String,
    #[serde(rename = "in")]
    pub path: String,
    pub by: String,
    /// Days since the last edit.
    pub age: f64,
    pub body: String,
    /// How often Ana opened it in 90 days, and days since the last time.
    pub visits: Option<(u32, f64)>,
    #[serde(default)]
    pub favourite: bool,
    #[serde(default)]
    pub list: Readers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Readers {
    #[default]
    Everyone,
    /// Only Ana, who searches.
    Ana,
    /// Ana may not read it.
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Title,
    TitleTypo,
    Body,
    BodyTypo,
    Person,
    Code,
    Phrase,
    Common,
    Joined,
    Forms,
    Language,
    Forgiving,
    Meaning,
    Personal,
    /// Typed on the wrong keyboard layout.
    Layout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Set {
    Tune,
    Check,
    /// Written last and run once, to see how well the rules carry over.
    Fresh,
    /// By somebody else, who did not know the rules.
    Independent,
    /// What a family or a small company types, much of it in German. For choosing rules.
    Notes,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Query {
    pub kind: Kind,
    pub text: String,
    pub want: Vec<String>,
    #[serde(default)]
    pub also: Vec<String>,
    pub set: Set,
}

#[derive(Debug, Deserialize)]
pub struct Topics {
    pub topic: Vec<Topic>,
    pub titles: Titles,
    pub people: People,
    pub languages: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
pub struct Topic {
    pub words: String,
}

#[derive(Debug, Deserialize)]
pub struct Titles {
    pub kinds: String,
    pub projects: String,
}

#[derive(Debug, Deserialize)]
pub struct People {
    pub names: String,
}

fn read_pages(file: &str, text: &str) -> Result<Vec<WrittenPage>> {
    #[derive(Deserialize)]
    struct File {
        page: Vec<WrittenPage>,
    }
    let file = toml::from_str::<File>(text).with_context(|| file.to_owned())?;
    Ok(file.page)
}

pub fn written_pages() -> Result<Vec<WrittenPage>> {
    read_pages("pages.toml", PAGES)
}

/// The pages that [`notes_queries`] look for, besides the others.
pub fn notes_pages() -> Result<Vec<WrittenPage>> {
    read_pages("pages-notes.toml", MORE_PAGES)
}

fn read_queries(file: &str, text: &str) -> Result<Vec<Query>> {
    #[derive(Deserialize)]
    struct File {
        query: Vec<Query>,
    }
    Ok(toml::from_str::<File>(text)
        .with_context(|| file.to_owned())?
        .query)
}

/// Our own queries. Filler pages are kept from answering them.
pub fn queries() -> Result<Vec<Query>> {
    read_queries("queries.toml", QUERIES)
}

/// The reviewer's queries. The corpus does not know them.
pub fn independent_queries() -> Result<Vec<Query>> {
    read_queries("queries-independent.toml", INDEPENDENT)
}

/// Queries for [`notes_pages`]. The corpus does not know them.
pub fn notes_queries() -> Result<Vec<Query>> {
    read_queries("queries-notes.toml", NOTES)
}

pub fn topics() -> Result<Topics> {
    toml::from_str(TOPICS).context("topics.toml")
}

/// Ordered by how common they are, roughly.
pub fn english() -> Vec<String> {
    WORDS.lines().map(str::to_owned).collect()
}

pub fn function_words() -> Vec<String> {
    FUNCTION_WORDS.lines().map(str::to_owned).collect()
}
