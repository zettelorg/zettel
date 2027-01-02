//! Asks a model what a trial has to know of it.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::time::Duration;

use tokio::time::{Instant, sleep};
use uuid::Uuid;
use zettel_ai::{Endpoint, Trouble as Why};
use zettel_api::MeaningTrialId;
use zettel_db::meaning::TriedModel;
use zettel_meaning::ruler::{self, Judgement};
use zettel_meaning::{MadeBy, NoDirection, PassageVector, QueryVector, Said, Size};

use super::known::{InFront, KINDS, in_front};
use super::remote::Stuck;
use super::sample;
use super::trial::{Fit, Unfit, Wish, Words};

/// For one request. The first one may have to load the model.
const LIMIT: Duration = Duration::from_mins(3);
/// So many texts go at once.
const AT_ONCE: usize = 8;
/// How often a provider that is busy is asked again, and how long it is waited for at most.
const TRIES: u32 = 5;
const LONGEST_WAIT: Duration = Duration::from_mins(1);
/// How long texts are that it has to read to their end, as [`Said::weight`] counts. The first is as long as any piece of a page.
const LENGTHS: [usize; 7] = [1_400, 1_000, 750, 500, 350, 250, 150];
/// A model for which two texts are as near as this has not read where they differ.
const NOT_READ: f32 = 0.9999;
/// Words in front of a text that nobody has asked for have to find so many more pages than nothing does. The questions are few, and of
/// eight ways one is always a little better by chance.
const WORTH_IT: usize = 2;

/// A model that is being tried.
pub(super) struct Model<'a> {
    endpoint: Endpoint,
    wish: &'a Wish,
    /// How many numbers it is asked for.
    size: Option<Size>,
}

/// What was found out.
pub(super) struct Looked {
    pub(super) fit: Fit,
    /// What it makes of the fixed text.
    pub(super) sample: Vec<f32>,
}

/// What stands in front of a question and of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Front {
    question: String,
    page: String,
}

impl From<InFront> for Front {
    fn from(in_front: InFront) -> Self {
        Self {
            question: in_front.of_question.to_owned(),
            page: in_front.of_page.to_owned(),
        }
    }
}

/// What to try, and where that comes from.
fn fronts(wish: &Wish) -> (Vec<Front>, Words) {
    let entered = (&wish.before_question, &wish.before_page);
    let known = in_front(wish.model.as_str());
    if let (None, None) = entered {
        return match known {
            Some(known) => (vec![known.into()], Words::Known),
            None => (KINDS.map(Front::from).to_vec(), Words::Tried),
        };
    }
    let known = known.map(Front::from).unwrap_or(KINDS[0].into());
    let front = Front {
        question: entered.0.clone().unwrap_or(known.question),
        page: entered.1.clone().unwrap_or(known.page),
    };
    (vec![front], Words::Entered)
}

/// The made-up pages as a model has read them, and how long it took for a piece.
type ReadPages = (Vec<(usize, PassageVector)>, Duration);

/// Of several ways the one with which it has found the most. The first one has nothing in front, and stays unless another one is
/// clearly better.
fn best(
    judged: Vec<(Front, Judgement, Duration)>,
    has_choice: bool,
) -> Option<(Front, Judgement, Duration)> {
    let of_nothing = judged
        .first()
        .filter(|(front, ..)| has_choice && front.page.is_empty() && front.question.is_empty());
    let least = of_nothing.map_or(0, |(_, nothing, _)| nothing.right + WORTH_IT);
    let of_nothing = of_nothing.cloned();
    // Of equal ones the first.
    let most = judged
        .into_iter()
        .rev()
        .max_by_key(|(_, it, _)| (it.right, Reverse(it.wrong + it.wrong_elsewhere)));
    most.filter(|(_, it, _)| it.right >= least).or(of_nothing)
}

impl<'a> Model<'a> {
    pub(super) fn new(endpoint: Endpoint, wish: &'a Wish) -> Self {
        Self {
            endpoint,
            wish,
            size: None,
        }
    }

    pub(super) async fn look_at(&mut self) -> Result<Looked, Unfit> {
        let size = self.find_size(self.wish.size).await?;
        let (fronts, words) = fronts(self.wish);
        // With the longest of them, so that it holds for each.
        let before = fronts.iter().map(|it| it.page.as_str());
        let before = before.max_by_key(|it| it.len()).unwrap_or_default();
        let longest = self.find_longest(before).await?;
        let found = self.find_front(fronts, size, longest).await?;
        self.looked(found, (size, longest), words).await
    }

    /// The same with fewer numbers.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be asked for that, or is of no use then.
    pub(super) async fn with_fewer(&mut self, first: &Looked, size: Size) -> Result<Looked, Unfit> {
        let Fit { tried, words, .. } = &first.fit;
        let size = self.find_size(Some(size)).await?;
        let front = Front {
            question: tried.before_question.clone(),
            page: tried.before_page.clone(),
        };
        let longest = tried.longest.and_then(|it| usize::try_from(it).ok());
        let found = self.find_front(vec![front], size, longest).await?;
        self.looked(found, (size, longest), *words).await
    }

    /// With which of these it finds the most.
    async fn find_front(
        &self,
        fronts: Vec<Front>,
        size: Size,
        longest: Option<usize>,
    ) -> Result<(Front, Judgement, Duration), Unfit> {
        let made_by = MadeBy::model(size, &["a trial"]);
        let has_choice = fronts.len() > 1;
        let mut pages: HashMap<String, ReadPages> = HashMap::new();
        let (mut judged, mut first) = (Vec::new(), None);
        for front in fronts {
            let read = match pages.remove(&front.page) {
                Some(read) => read,
                None => self.read_pages(made_by, &front.page, longest).await?,
            };
            let asked = self.ask_questions(made_by, &front.question).await?;
            match ruler::judge(&read.0, &asked) {
                Ok(found) => judged.push((front.clone(), found, read.1)),
                Err(error) => first = first.or(Some(error)),
            }
            pages.insert(front.page, read);
        }
        let refusal = first.unwrap_or(ruler::NoThreshold::NoDifference);
        best(judged, has_choice).ok_or_else(|| refusal.into())
    }

    /// Writes down what was found, with what it makes of the fixed text.
    async fn looked(
        &self,
        (front, judged, for_a_piece): (Front, Judgement, Duration),
        (size, longest): (Size, Option<usize>),
        words: Words,
    ) -> Result<Looked, Unfit> {
        let sample = self.ask(&[sample::text(&front.page)]).await?;
        let sample = sample.into_iter().next().unwrap_or_default();
        let mut tried = TriedModel {
            model: self.wish.model.clone(),
            series: Uuid::now_v7(),
            size,
            sends_size: self.size.is_some(),
            before_question: front.question,
            before_page: front.page,
            longest: longest.and_then(|it| u32::try_from(it).ok()),
            least: judged.least,
            sample: Vec::new(),
            english_alone: judged.knows_english_alone(),
        };
        tried.sample = sample::store(tried.made_by(), &sample).ok_or(Unfit::NoDirection)?;
        let fit = Fit {
            id: MeaningTrialId::generate(),
            tried,
            right: judged.right,
            wrong: judged.wrong,
            wrong_elsewhere: judged.wrong_elsewhere,
            words,
            for_a_piece,
        };
        Ok(Looked { fit, sample })
    }

    /// Sends some texts, and once more if it is busy.
    async fn ask(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, Unfit> {
        let mut tries = 0;
        loop {
            tries += 1;
            let size = self.size.map(Size::numbers);
            let broken = match self
                .endpoint
                .vectors(self.wish.model.as_str(), texts, size, LIMIT)
                .await
            {
                Ok(vectors) => return Ok(vectors),
                Err(broken) => broken,
            };
            if broken.trouble != Why::Busy || tries == TRIES {
                return Err(Stuck::from(broken).into());
            }
            let wait = broken.wait.unwrap_or(Duration::from_secs(5));
            sleep(wait.min(LONGEST_WAIT)).await;
        }
    }

    /// All of them, a few at a time.
    async fn ask_all(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, Unfit> {
        let mut vectors = Vec::new();
        for some in texts.chunks(AT_ONCE) {
            vectors.extend(self.ask(some).await?);
        }
        Ok(vectors)
    }

    async fn find_size(&mut self, wanted: Option<Size>) -> Result<Size, Unfit> {
        let text = [sample::text("")];
        let given = self.ask(&text).await?.first().map_or(0, Vec::len);
        let Some(wanted) = wanted.filter(|wanted| wanted.numbers() != given) else {
            return Size::new(given).ok_or(Unfit::Size(given));
        };
        self.size = Some(wanted);
        let given = self.ask(&text).await?.first().map_or(0, Vec::len);
        (given == wanted.numbers())
            .then_some(wanted)
            .ok_or(Unfit::OtherSize(given))
    }

    /// The longest text that it reads to its end, by weight. `None` if that is every piece of a page.
    async fn find_longest(&self, before: &str) -> Result<Option<usize>, Unfit> {
        for (at, length) in LENGTHS.into_iter().enumerate() {
            if self.reads_to_the_end(before, length).await? {
                return Ok((at > 0).then_some(length));
            }
        }
        Err(Unfit::ReadsTooLittle)
    }

    /// Whether it makes something else of two texts of this length that differ at their ends alone: in a language that has few
    /// letters in a word of a model, and in one that has many.
    async fn reads_to_the_end(&self, before: &str, length: usize) -> Result<bool, Unfit> {
        let ends = [" The boiler is broken.", " We sing in the garden."];
        let texts = [LATIN, JAPANESE].into_iter().flat_map(|(line, weight)| {
            let long = line.repeat(length.saturating_sub(ends[0].len()) / weight);
            ends.map(|end| format!("{before}{long}{end}"))
        });
        let texts: Vec<String> = texts.collect();
        let vectors = match self.ask(&texts).await {
            Ok(vectors) => vectors,
            // One that says so is as good as one that is noticed.
            Err(Unfit::Stuck(Stuck::Provider(broken)))
                if matches!(broken.trouble, Why::TooLong | Why::Refused) =>
            {
                return Ok(false);
            }
            Err(error) => return Err(error),
        };
        let size = Size::new(vectors.first().map_or(0, Vec::len)).ok_or(Unfit::NoDirection)?;
        let made_by = MadeBy::model(size, &["a trial"]);
        let (pairs, _) = vectors.as_chunks::<2>();
        for [one, other] in pairs {
            let query = QueryVector::of(made_by, one)?;
            let passage = PassageVector::of(made_by, other)?;
            if query.cosine(&passage) > Some(NOT_READ) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Has it read the made-up pages.
    async fn read_pages(
        &self,
        made_by: MadeBy,
        before: &str,
        longest: Option<usize>,
    ) -> Result<ReadPages, Unfit> {
        let mut pieces = Vec::new();
        for (page, said) in ruler::passages() {
            divide(said, longest, &mut |said| pieces.push((page, said)));
        }
        let texts = pieces.iter().map(|(_, said)| format!("{before}{said}"));
        let texts: Vec<String> = texts.collect();
        let began = Instant::now();
        let read = self.ask_all(&texts).await?;
        let took = began.elapsed();
        let passages = pieces.iter().zip(&read);
        let passages = passages.map(|((page, _), it)| Ok((*page, PassageVector::of(made_by, it)?)));
        let count = u32::try_from(texts.len()).unwrap_or(u32::MAX).max(1);
        let passages = passages.collect::<Result<Vec<_>, NoDirection>>()?;
        Ok((passages, took / count))
    }

    /// Asks it the questions about them.
    async fn ask_questions(
        &self,
        made_by: MadeBy,
        before: &str,
    ) -> Result<Vec<QueryVector>, Unfit> {
        let asked = ruler::questions();
        let asked = asked.iter().map(|it| format!("{before}{}", it.text));
        let asked = self.ask_all(&asked.collect::<Vec<_>>()).await?;
        let asked = asked.iter().map(|it| QueryVector::of(made_by, it));
        Ok(asked.collect::<Result<Vec<_>, NoDirection>>()?)
    }
}

/// A line that says nothing, with its weight.
const LATIN: (&str, usize) = ("It was a day like any other, and nobody said much. ", 53);
const JAPANESE: (&str, usize) = ("いつもと同じ一日で、誰もあまり話しませんでした。", 48);

/// As a page is divided for a model that reads no more than this.
fn divide(said: Said, longest: Option<usize>, each: &mut dyn FnMut(Said)) {
    let parts = if longest.is_some_and(|longest| said.weight() > longest) {
        said.divided()
    } else {
        None
    };
    match parts {
        Some(parts) => parts
            .into_iter()
            .for_each(|part| divide(part, longest, each)),
        None => each(said),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_that_nobody_has_asked_for_have_to_be_worth_it() {
        let of = |which: usize, right, wrong| {
            let judged = Judgement {
                right,
                wrong,
                ..Judgement::OF_BUILT_IN
            };
            (Front::from(KINDS[which]), judged, Duration::ZERO)
        };
        let chosen = |judged: Vec<_>| best(judged, true).unwrap().0;
        let kind = |which: usize| Front::from(KINDS[which]);
        assert_eq!(chosen(vec![of(0, 14, 0), of(1, 15, 0)]), kind(0));
        assert_eq!(
            chosen(vec![of(0, 14, 0), of(1, 15, 0), of(3, 19, 1)]),
            kind(3)
        );
        assert_eq!(
            chosen(vec![of(0, 14, 0), of(1, 20, 3), of(3, 20, 1)]),
            kind(3)
        );
        assert_eq!(
            chosen(vec![of(0, 14, 0), of(1, 20, 1), of(3, 20, 1)]),
            kind(1)
        );
        // Without any it is of no use at all.
        assert_eq!(chosen(vec![of(2, 11, 0)]), kind(2));
        assert!(best(Vec::new(), true).is_none());
    }
}
