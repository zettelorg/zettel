//! [`zettel_find::TitleIndex`] for JavaScript. There is no logic here: a rule in this crate would hold
//! in the browser and not on the server.
//!
//! After a panic the memory of the module may be in any state. The hook writes what happened to the
//! console, and JavaScript gets a `RuntimeError`; load the module again then.

use wasm_bindgen::prelude::wasm_bindgen;
use zettel_find::{Certainty, Days, FoundBy, Visits};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console)]
    fn error(message: &str);
}

#[wasm_bindgen(start)]
fn start() {
    std::panic::set_hook(Box::new(|panic| error(&panic.to_string())));
}

/// Finds pages by their titles.
#[wasm_bindgen]
#[derive(Debug, Default)]
pub struct TitleIndex(zettel_find::TitleIndex);

/// A page to be found. An index takes it over, so it cannot be used twice.
#[wasm_bindgen]
#[derive(Debug)]
pub struct TitleRow(zettel_find::TitleRow);

/// What the person did with a page.
#[wasm_bindgen]
#[derive(Debug)]
pub struct Visit(u32, Visits);

/// A page that was found.
#[wasm_bindgen(getter_with_clone)]
#[derive(Debug)]
pub struct TitleHit {
    /// The number of its row.
    #[wasm_bindgen(readonly)]
    pub number: u32,
    /// Which of its other names was found, or `undefined` if it was the title.
    #[wasm_bindgen(readonly)]
    pub name: Option<usize>,
    /// What to highlight in that title or name: a start and an end, then the next pair, as offsets of
    /// the string.
    #[wasm_bindgen(readonly)]
    pub marks: Vec<u32>,
    /// Whether a word is missing in it, or was taken for another one. If the server has pages with all that
    /// was typed, those are meant and not this.
    #[wasm_bindgen(readonly)]
    pub guessed: bool,
}

#[wasm_bindgen]
impl TitleRow {
    /// `number` comes back in a hit. Equal pages are ordered by it, so number them in the order of
    /// their ids. `age` is in days since the last edit. `above` is the number of the row of the page
    /// this one is in, or `undefined` at the top and below a page that has no row.
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(
        number: u32,
        title: String,
        names: Vec<String>,
        age: f64,
        above: Option<u32>,
    ) -> Self {
        let age = Days::new(age);
        Self(zettel_find::TitleRow {
            number,
            title,
            names,
            age,
            above,
        })
    }
}

#[wasm_bindgen]
impl Visit {
    /// `score_milli` is that of `RecentPage`, and `since` the days since its `visited_at`.
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(number: u32, score_milli: u32, since: f64) -> Self {
        Self(number, Visits::as_of_now(score_milli, Days::new(since)))
    }
}

#[wasm_bindgen]
impl TitleIndex {
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets every row and takes these.
    pub fn replace(&mut self, rows: Vec<TitleRow>) {
        self.0.replace(rows.into_iter().map(|row| row.0));
    }

    /// Adds or replaces the rows of `changed`, and takes away those numbered in `removed`.
    pub fn patch(&mut self, changed: Vec<TitleRow>, removed: Vec<u32>) {
        self.0.patch(changed.into_iter().map(|row| row.0), removed);
    }

    /// Takes the recent pages and the numbers of the favourites, in place of what it had.
    pub fn personal(&mut self, recent: Vec<Visit>, favourites: Vec<u32>) {
        let recent = recent.into_iter().map(|visit| (visit.0, visit.1));
        self.0.personal(recent, favourites);
    }

    /// The best 50 pages for what was typed so far, the best first.
    #[must_use]
    pub fn search(&self, text: &str) -> Vec<TitleHit> {
        self.0
            .search(text)
            .into_iter()
            .map(TitleHit::from)
            .collect()
    }
}

impl From<zettel_find::TitleHit> for TitleHit {
    fn from(hit: zettel_find::TitleHit) -> Self {
        Self {
            guessed: match hit.certainty {
                Certainty::Complete => false,
                Certainty::Guessed => true,
            },
            number: hit.number,
            name: match hit.by {
                FoundBy::Title => None,
                FoundBy::Name(at) => Some(at),
            },
            marks: hit
                .marks
                .iter()
                .flat_map(|mark| [mark.start, mark.end])
                .collect(),
        }
    }
}
