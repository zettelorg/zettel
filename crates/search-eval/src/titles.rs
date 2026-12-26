//! The title search of the browser, over what Ana can read.

use anyhow::Result;
use zettel_find::{Days, TitleIndex, TitleRow, Visits};

use crate::corpus::{Corpus, Page, ana_can_read};
use crate::data::{self, Kind, Query};

/// The pages Ana can read in the judged workspace, in order.
pub fn readable(corpus: &Corpus) -> impl Iterator<Item = Page> {
    (0..corpus.size())
        .filter(|number| corpus.workspace_of(*number) == 0)
        .map(|number| corpus.page(number))
        .filter(|page| ana_can_read(page.list))
}

/// An index of these pages by title, as Ana's browser has it. The rows have the pages' numbers.
#[must_use]
pub fn index(pages: &[Page]) -> TitleIndex {
    let mut index = TitleIndex::default();
    index.replace(pages.iter().map(|page| TitleRow {
        number: page.number,
        title: page.title.clone(),
        names: Vec::new(),
        age: Days::new(page.age),
    }));
    let visits = pages.iter().filter_map(|page| {
        let (score, since) = page.visits?;
        Some((page.number, Visits::new(f64::from(score), Days::new(since))))
    });
    let favourites = pages.iter().filter(|page| page.favourite);
    index.personal(visits, favourites.map(|page| page.number));
    index
}

/// Whether titles alone can answer a query.
fn is_about_titles(query: &Query) -> bool {
    match query.kind {
        Kind::Title | Kind::TitleTypo | Kind::Personal | Kind::Common | Kind::Joined => true,
        Kind::Body
        | Kind::BodyTypo
        | Kind::Person
        | Kind::Code
        | Kind::Phrase
        | Kind::Forms
        | Kind::Language
        | Kind::Forgiving
        | Kind::Meaning
        | Kind::Layout => false,
    }
}

/// Our own queries about titles.
pub fn queries() -> Result<Vec<Query>> {
    Ok(data::queries()?
        .into_iter()
        .filter(is_about_titles)
        .collect())
}

/// The reviewer's queries about titles.
pub fn independent_queries() -> Result<Vec<Query>> {
    let queries = data::independent_queries()?.into_iter();
    Ok(queries.filter(is_about_titles).collect())
}
