//! What the pages are called that a model was shown for a question, for when it says a title in the place of a number.

use std::collections::BTreeMap;

use zettel_api::PageId;

#[derive(Debug, Default)]
pub(super) struct Titles(BTreeMap<PageId, String>);

fn as_one_says_it(title: &str) -> String {
    title.trim().to_lowercase()
}

impl Titles {
    pub(super) fn note(&mut self, page: PageId, title: &str) {
        self.0.insert(page, as_one_says_it(title));
    }

    /// The page with this whole title. `None` if there is none, or more than one.
    pub(super) fn called(&self, title: &str) -> Option<PageId> {
        let title = as_one_says_it(title);
        let mut found = self.0.iter().filter(|(_, known)| **known == title);
        match (found.next(), found.next()) {
            (Some((page, _)), None) if !title.is_empty() => Some(*page),
            _ => None,
        }
    }

    pub(super) fn forget(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_means_the_one_page_that_is_called_so() {
        let [kitchen, other, twin] = [(); 3].map(|()| PageId::generate());
        let mut titles = Titles::default();
        titles.note(kitchen, "Kitchen 2");
        titles.note(other, "Bath");
        assert_eq!(titles.called(" kitchen 2 "), Some(kitchen));
        assert_eq!(titles.called("Kitchen"), None);
        titles.note(twin, "bath");
        assert_eq!(titles.called("Bath"), None, "two are called so");
        titles.note(twin, "");
        assert_eq!(titles.called(""), None);
        titles.forget();
        assert_eq!(titles.called("Kitchen 2"), None);
    }
}
