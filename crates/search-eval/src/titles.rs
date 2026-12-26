//! The title search of the browser, over what Ana can read.

use anyhow::Result;
use zettel_find::constants::VISITS_HALF_LIFE;
use zettel_find::{Days, TitleIndex, TitleRow, Visits};

use crate::corpus::{Corpus, Page, ana_can_read};
use crate::data::{self, Kind, Query};
use crate::random::whole_part;

/// The pages of the judged workspace, in order.
pub fn all(corpus: &Corpus) -> impl Iterator<Item = Page> {
    (0..corpus.size())
        .filter(|number| corpus.workspace_of(*number) == 0)
        .map(|number| corpus.page(number))
}

/// Those that Ana can read.
pub fn readable(corpus: &Corpus) -> impl Iterator<Item = Page> {
    all(corpus).filter(|page| ana_can_read(page.list))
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
        above: None,
    }));
    let visits = pages.iter().filter_map(|page| {
        let (score_milli, since) = recent(page)?;
        Some((
            page.number,
            Visits::as_of_now(score_milli, Days::new(since)),
        ))
    });
    let favourites = pages.iter().filter(|page| page.favourite);
    index.personal(visits, favourites.map(|page| page.number));
    index
}

/// What the server tells the browser of Ana's visits: the score as it is now, in thousandths, and the
/// days since the last one.
fn recent(page: &Page) -> Option<(u32, f64)> {
    let (visits, since) = page.visits?;
    let left = (-since / VISITS_HALF_LIFE).exp2();
    Some((whole_part(f64::from(visits) * left * 1_000.0), since))
}

/// The rows of a workspace of `size` pages, and what every query about titles finds there. The tests of the
/// browser file compare their hits with it. One line each, the fields separated by tabs:
///
/// - `row`, number, days since the edit, `favourite` or nothing, score in thousandths and days since
///   the last visit or twice nothing, title;
/// - `query`, text, and each hit as `number:start,end,start,end` with a space between hits.
pub fn expected_hits(size: u32) -> Result<String> {
    let corpus = Corpus::new(1, size)?;
    let pages: Vec<_> = readable(&corpus).collect();
    let index = index(&pages);
    let rows = pages.iter().map(|page| {
        let favourite = if page.favourite { "favourite" } else { "" };
        let recent = recent(page).map(|(score, since)| format!("{score}\t{since}"));
        let recent = recent.unwrap_or_else(|| "\t".to_owned());
        let Page {
            number, age, title, ..
        } = page;
        format!("row\t{number}\t{age}\t{favourite}\t{recent}\t{title}\n")
    });
    let queries = queries()?.into_iter().chain(independent_queries()?);
    let hits = queries.map(|query| {
        let hits = index.search(&query.text).into_iter().map(|hit| {
            let marks = hit.marks.iter().flat_map(|mark| [mark.start, mark.end]);
            let marks: Vec<_> = marks.map(|place| place.to_string()).collect();
            format!("{}:{}", hit.number, marks.join(","))
        });
        format!(
            "query\t{}\t{}\n",
            query.text,
            hits.collect::<Vec<_>>().join(" ")
        )
    });
    Ok(rows.chain(hits).collect())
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
