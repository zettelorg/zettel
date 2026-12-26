//! The titles one person can read, by the words in them.

use std::collections::BTreeMap;

use zettel_text::title_key;

/// The most hits one search returns.
const MOST_HITS: usize = 50;

/// A page to be found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleRow {
    /// Chosen by the caller, who gets it back in a [`TitleHit`]. No two rows share one.
    pub number: u32,
    pub title: String,
}

/// A page that was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TitleHit {
    /// The number of its [`TitleRow`].
    pub number: u32,
}

/// Finds titles by their words.
#[derive(Debug, Default)]
pub struct TitleIndex {
    /// The folded words of each title, by the number of its row.
    titles: BTreeMap<u32, Vec<String>>,
}

impl TitleIndex {
    /// Forgets every row and takes these.
    pub fn replace(&mut self, rows: impl IntoIterator<Item = TitleRow>) {
        self.titles = rows
            .into_iter()
            .map(|row| (row.number, words(&row.title)))
            .collect();
    }

    /// The titles with every word of `text`.
    #[must_use]
    pub fn search(&self, text: &str) -> Vec<TitleHit> {
        let wanted = words(text);
        if wanted.is_empty() {
            return Vec::new();
        }
        self.titles
            .iter()
            .filter(|(_, title)| wanted.iter().all(|word| title.contains(word)))
            .map(|(number, _)| TitleHit { number: *number })
            .take(MOST_HITS)
            .collect()
    }
}

fn words(text: &str) -> Vec<String> {
    title_key(text)
        .map(|key| key.as_str().split(' ').map(str::to_owned).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(titles: &[(u32, &str)]) -> TitleIndex {
        let mut index = TitleIndex::default();
        index.replace(titles.iter().map(|(number, title)| TitleRow {
            number: *number,
            title: (*title).to_owned(),
        }));
        index
    }

    fn found(index: &TitleIndex, text: &str) -> Vec<u32> {
        index.search(text).iter().map(|hit| hit.number).collect()
    }

    #[test]
    fn titles_are_found_by_their_words() {
        let index = index(&[(7, "Café budget"), (3, "Budget 2026"), (9, "Roadmap")]);
        assert_eq!(found(&index, "BUDGET"), [3, 7]);
        assert_eq!(found(&index, "budget cafe"), [7]);
        assert_eq!(found(&index, "budget holiday"), [0_u32; 0]);
        assert_eq!(found(&index, " … "), [0_u32; 0]);
    }

    #[test]
    fn replacing_forgets_the_old_rows() {
        let mut index = index(&[(7, "Budget")]);
        index.replace([]);
        assert_eq!(found(&index, "budget"), [0_u32; 0]);
    }
}
