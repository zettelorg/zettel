//! [`zettel_find::TitleIndex`] for JavaScript. There is no logic here: a rule in this crate would hold
//! in the browser and not on the server.

use wasm_bindgen::prelude::wasm_bindgen;
use zettel_find::TitleRow;

/// Finds pages by their titles.
#[wasm_bindgen]
#[derive(Debug, Default)]
pub struct TitleIndex(zettel_find::TitleIndex);

#[wasm_bindgen]
impl TitleIndex {
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets every row and takes these: `titles[i]` belongs to `numbers[i]`.
    pub fn replace(&mut self, numbers: Vec<u32>, titles: Vec<String>) {
        let rows = numbers.into_iter().zip(titles);
        self.0
            .replace(rows.map(|(number, title)| TitleRow { number, title }));
    }

    /// The numbers of the rows that `text` finds.
    #[must_use]
    pub fn search(&self, text: &str) -> Vec<u32> {
        let hits = self.0.search(text);
        hits.into_iter().map(|hit| hit.number).collect()
    }
}
