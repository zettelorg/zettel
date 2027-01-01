//! How near is near, for a model that nobody has measured.
//!
//! Each model has cosines of its own: for one 0.4 is near, and for another one two texts that have nothing in common are at 0.5.
//! So a few made-up pages come with the server, with questions that one of them answers and questions that none does. A model
//! reads all of that once ([`passages`], [`questions`]), and [`judge`] says from where on it is near for this one.
//!
//! The model that comes with the server is the ruler. Its threshold of [`BUILT_IN`] was chosen with other pages. Any other
//! model gets the one that is as far above the questions without an answer, counted in their spread, or as far on the way from
//! those to the questions with one, whichever is lower. **Only English questions decide**: many models know little else, and give
//! any two texts in another language high cosines.
//!
//! What was measured is in `docs/testing.md`, and that this rule was chosen after seeing some of it.

use std::cmp::Reverse;
use std::collections::BTreeSet;

use zettel_text::{Block, BlockKind};

use super::vector::{PassageVector, QueryVector};
use super::{OfText, Piece, Said, cut};

/// The threshold of the model that comes with the server.
pub const BUILT_IN: f32 = 0.43;
/// How far that is above the mean of the English questions without an answer, in standard deviations of those.
const DEVIATIONS: f32 = 2.505;
/// How far it is on the way from there to the mean of those that have one. 1 is that mean.
const WAY: f32 = 1.102;
/// So many of the pages that are near are shown, as in a search.
const SHOWN: usize = 5;
/// A model that shows fewer of the [`Judgement::ENGLISH`] pages than this finds too little. The one that comes with the server shows 14.
const LEAST_RIGHT: usize = 10;
/// Of the questions in other languages that have no answer, as many as this with a page say that it does not know those
/// languages.
const MANY_WRONG: usize = 3;

const TEXT: &str = include_str!("pages.txt");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Language {
    English,
    Other,
}

/// What somebody could look for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Question {
    pub text: &'static str,
    /// The number of the page that answers it.
    answer: Option<usize>,
    language: Language,
}

#[derive(Debug)]
struct Page {
    title: &'static str,
    blocks: Vec<Block<'static>>,
}

/// What a line of `pages.txt` is, by how it begins.
enum Line {
    /// The questions below it have no answer.
    Nothing(Language),
    Page(Language, &'static str),
    Question(&'static str),
    Heading(&'static str),
    Text(&'static str),
}

fn line(line: &'static str) -> Line {
    if let Some(rest) = line.strip_prefix("= nothing") {
        return Line::Nothing(if rest.is_empty() {
            Language::English
        } else {
            Language::Other
        });
    }
    if let Some(page) = line.strip_prefix("= ") {
        let (of, title) = page.split_once(' ').unwrap_or(("", page));
        let language = if of == "en" {
            Language::English
        } else {
            Language::Other
        };
        return Line::Page(language, title);
    }
    if let Some(text) = line.strip_prefix("? ") {
        return Line::Question(text);
    }
    line.strip_prefix("# ")
        .map_or(Line::Text(line), Line::Heading)
}

fn read() -> (Vec<Page>, Vec<Question>) {
    let (mut pages, mut questions): (Vec<Page>, Vec<Question>) = (Vec::new(), Vec::new());
    let (mut language, mut has_answer) = (Language::English, true);
    let add = |pages: &mut Vec<Page>, kind, text| {
        let page = pages.last_mut();
        page.into_iter()
            .for_each(|page| page.blocks.push(Block { kind, text }));
    };
    for text in TEXT.lines().filter(|line| !line.is_empty()) {
        match line(text) {
            Line::Nothing(of) => (language, has_answer) = (of, false),
            Line::Page(of, title) => {
                language = of;
                let blocks = Vec::new();
                pages.push(Page { title, blocks });
            }
            Line::Question(text) => questions.push(Question {
                text,
                answer: pages.len().checked_sub(1).filter(|_| has_answer),
                language,
            }),
            Line::Heading(text) => add(&mut pages, BlockKind::Heading, text),
            Line::Text(text) => add(&mut pages, BlockKind::Text, text),
        }
    }
    (pages, questions)
}

/// What a model has to read of the pages, in their order, each with the number of its page.
#[must_use]
pub fn passages() -> Vec<(usize, Said)> {
    let (pages, _) = read();
    let pieces = pages.iter().enumerate().flat_map(|(number, page)| {
        let pieces = cut(page.title, page.blocks.iter().copied());
        pieces.map(move |piece: Piece<'_, OfText>| (number, piece.said()))
    });
    pieces.collect()
}

/// What is asked about them.
#[must_use]
pub fn questions() -> Vec<Question> {
    read().1
}

/// What a model made of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Judgement {
    /// The least cosine of a page that is near.
    pub least: f32,
    /// So many of the [`Judgement::ENGLISH`] questions that have an answer show its page.
    pub right: usize,
    /// So many of the [`Judgement::UNANSWERED`] English questions that have none show a page all the same.
    pub wrong: usize,
    /// So many of the [`Judgement::FOREIGN`] questions in other languages that have none show a page.
    pub wrong_elsewhere: usize,
}

impl Judgement {
    /// Of the model that comes with the server, for whoever compares another one with it.
    pub const OF_BUILT_IN: Self = Self {
        least: BUILT_IN,
        right: 14,
        wrong: 0,
        wrong_elsewhere: 0,
    };
    pub const ENGLISH: usize = 31;
    pub const UNANSWERED: usize = 26;
    pub const FOREIGN: usize = 14;

    /// Whether questions in other languages than English show what has nothing to do with them.
    #[must_use]
    pub fn knows_english_alone(&self) -> bool {
        self.wrong_elsewhere >= MANY_WRONG
    }
}

/// There is no threshold for this model with which it would be of use.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
pub enum NoThreshold {
    #[error("these are not the numbers of one model for all texts")]
    Incomplete,
    /// Questions that no page answers are as near to some page as the others are to the right one.
    #[error("what answers a question is no nearer than anything else")]
    NoDifference,
    /// Where nothing wrong is near, hardly anything that is right is either.
    #[error("it shows {right} of {} right pages", Judgement::ENGLISH)]
    TooFewRight { right: usize },
}

/// The pages by how near they are to a question, the nearest first.
fn nearest(query: &QueryVector, passages: &[(usize, PassageVector)]) -> Option<Vec<(f32, usize)>> {
    let cosines = passages
        .iter()
        .map(|(page, passage)| Some((query.cosine(passage)?, *page)));
    let mut cosines: Vec<(f32, usize)> = cosines.collect::<Option<_>>()?;
    cosines.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut seen = BTreeSet::new();
    cosines.retain(|(_, page)| seen.insert(Reverse(*page)));
    Some(cosines)
}

fn mean(of: &[f32]) -> f32 {
    of.iter().sum::<f32>() / count(of.len())
}

/// A few dozen.
fn count(of: usize) -> f32 {
    u16::try_from(of).map_or(f32::INFINITY, f32::from)
}

/// Every question with the pages that are near to it.
type Asked<'a> = Vec<(&'a Question, Vec<(f32, usize)>)>;

fn ask<'a>(
    questions: &'a [Question],
    passages: &[(usize, PassageVector)],
    queries: &[QueryVector],
) -> Option<Asked<'a>> {
    if queries.len() != questions.len() {
        return None;
    }
    let asked = questions.iter().zip(queries).map(|(question, query)| {
        let nearest = nearest(query, passages)?;
        (!nearest.is_empty()).then_some((question, nearest))
    });
    asked.collect()
}

/// Where the cosines of the English questions are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Distances {
    /// The mean of the nearest page to each question that no page answers.
    pub others: f32,
    /// The standard deviation of those.
    pub spread: f32,
    /// The mean of the page that answers a question, over those that have one.
    pub right: f32,
}

impl Distances {
    fn of(asked: &Asked<'_>) -> Self {
        let english = || {
            let all = asked.iter();
            all.filter(|(it, _)| it.language == Language::English)
        };
        let unanswered = english().filter(|(it, _)| it.answer.is_none());
        let others: Vec<f32> = unanswered
            .filter_map(|(_, nearest)| nearest.first())
            .map(|(cosine, _)| *cosine)
            .collect();
        let right: Vec<f32> = english()
            .filter_map(|(it, nearest)| {
                let mut nearest = nearest.iter();
                nearest.find(|(_, page)| Some(*page) == it.answer)
            })
            .map(|(cosine, _)| *cosine)
            .collect();
        let middle = mean(&others);
        let squares: Vec<f32> = others.iter().map(|it| (it - middle).powi(2)).collect();
        Self {
            others: middle,
            spread: mean(&squares).sqrt(),
            right: mean(&right),
        }
    }

    fn least(self) -> f32 {
        let by_spread = self.others + DEVIATIONS * self.spread;
        by_spread.min(self.others + WAY * (self.right - self.others))
    }
}

/// Where the cosines of a model are: for the test that holds the numbers of this ruler to the model that comes with the server.
#[must_use]
pub fn distances(
    passages: &[(usize, PassageVector)],
    queries: &[QueryVector],
) -> Option<Distances> {
    let questions = questions();
    ask(&questions, passages, queries).map(|asked| Distances::of(&asked))
}

/// Finds the threshold. `passages` are those of [`passages`] in any parts, with their pages, and `queries` those of
/// [`questions`] in their order.
///
/// # Errors
///
/// Fails if this model cannot tell what answers a question from what does not.
pub fn judge(
    passages: &[(usize, PassageVector)],
    queries: &[QueryVector],
) -> Result<Judgement, NoThreshold> {
    let questions = questions();
    let asked = ask(&questions, passages, queries).ok_or(NoThreshold::Incomplete)?;
    let distances = Distances::of(&asked);
    let least = distances.least();
    let show = |language, has_answer: bool| {
        let of_these = asked
            .iter()
            .filter(move |(it, _)| it.language == language && it.answer.is_some() == has_answer);
        let show = of_these.filter(|(question, nearest)| {
            let mut near = nearest
                .iter()
                .take(SHOWN)
                .filter(|(cosine, _)| *cosine >= least);
            near.any(|(_, page)| question.answer.is_none_or(|answer| answer == *page))
        });
        show.count()
    };
    let right = show(Language::English, true);
    if distances.right <= distances.others {
        return Err(NoThreshold::NoDifference);
    }
    if right < LEAST_RIGHT {
        return Err(NoThreshold::TooFewRight { right });
    }
    Ok(Judgement {
        least,
        right,
        wrong: show(Language::English, false),
        wrong_elsewhere: show(Language::Other, false),
    })
}

#[cfg(test)]
mod tests {
    use super::super::made_by::{MadeBy, Size};
    use super::*;

    #[test]
    fn the_pages_and_questions_are_read() {
        let (pages, questions) = read();
        assert_eq!(pages.len(), 39);
        assert!(pages.iter().all(|page| !page.blocks.is_empty()));
        let count = |language, has_answer: bool| {
            let of = questions.iter().filter(|it| it.language == language);
            of.filter(|it| it.answer.is_some() == has_answer).count()
        };
        assert_eq!(count(Language::English, true), Judgement::ENGLISH);
        assert_eq!(count(Language::Other, false), Judgement::FOREIGN);
        assert_eq!(count(Language::English, false), Judgement::UNANSWERED);
        let boiler = &questions[0];
        assert_eq!(
            (boiler.text, boiler.answer),
            ("the heating does not work what now", Some(0))
        );
        assert_eq!(pages[0].title, "The boiler in the cellar");
        assert!(passages().len() > pages.len());
    }

    /// A model for which the answer is at `right` and every other page at `other`.
    fn model(right: f32, other: f32) -> (Vec<(usize, PassageVector)>, Vec<QueryVector>) {
        let made_by = MadeBy::model(Size::new(64).unwrap(), &["made up"]);
        let (pages, questions) = read();
        // Each page has a number of its own, and the first one is the same for all.
        let passages = (0..pages.len()).map(|page| {
            let mut numbers = vec![0.0; 64];
            numbers[page + 1] = 1.0;
            (page, PassageVector::of(made_by, &numbers).unwrap())
        });
        let queries = questions.iter().enumerate().map(|(n, question)| {
            let mut numbers = vec![other + count(n % 7) / 100.0; 64];
            numbers[0] = 0.0;
            if let Some(page) = question.answer {
                numbers[page + 1] = right;
            }
            // What is left of the length is where no page is.
            let sum: f32 = numbers[1..40].iter().map(|x| x * x).sum();
            numbers[40..].fill(0.0);
            numbers[63] = (1.0 - sum).max(0.0).sqrt();
            QueryVector::of(made_by, &numbers).unwrap()
        });
        (passages.collect(), queries.collect())
    }

    #[test]
    fn a_model_that_tells_them_apart_gets_a_threshold_between_the_two() {
        let (passages, queries) = model(0.6, 0.05);
        let judged = judge(&passages, &queries).unwrap();
        assert!(judged.least > 0.1 && judged.least < 0.6, "{judged:?}");
        assert_eq!((judged.right, judged.wrong_elsewhere), (31, 0));
        assert!(!judged.knows_english_alone());
    }

    #[test]
    fn a_model_that_does_not_is_refused() {
        let (passages, queries) = model(0.1, 0.1);
        let refused = judge(&passages, &queries);
        assert!(
            matches!(
                refused,
                Err(NoThreshold::NoDifference | NoThreshold::TooFewRight { .. })
            ),
            "{refused:?}"
        );
        let few = judge(&passages, &queries[1..]);
        assert_eq!(few, Err(NoThreshold::Incomplete));
        assert_eq!(judge(&[], &queries), Err(NoThreshold::Incomplete));
        let other = MadeBy::model(Size::new(64).unwrap(), &["another"]);
        let mut mixed = passages;
        mixed[0].1 = PassageVector::of(other, &[1.0; 64]).unwrap();
        assert_eq!(judge(&mixed, &queries), Err(NoThreshold::Incomplete));
    }
}
