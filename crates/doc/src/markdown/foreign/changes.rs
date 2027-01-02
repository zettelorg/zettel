//! What is different on the page from what the text says, and what each of it is about.

use std::collections::BTreeMap;

use super::Changed;

/// How many texts are kept for each kind of change, and how many characters of each.
const MOST_TOLD: usize = 20;
const MOST_CHARS: usize = 200;

/// A text that a change is about, such as the address of a link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    pub what: Changed,
    pub text: String,
    /// How often there was this one.
    pub times: usize,
}

/// How often each change was made, and the first texts that they are about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    counts: BTreeMap<Changed, usize>,
    told: Vec<Told>,
}

impl Changes {
    pub fn counts(&self) -> impl Iterator<Item = (Changed, usize)> {
        self.counts.iter().map(|(what, times)| (*what, *times))
    }

    /// At most twenty of each kind, each as often as it was there among those that were counted.
    #[must_use]
    pub fn told(&self) -> &[Told] {
        &self.told
    }

    pub(super) fn count(&mut self, what: Changed, times: usize) {
        if times > 0 {
            *self.counts.entry(what).or_default() += times;
        }
    }

    /// Counts one, and keeps the beginning of the text that it is about.
    pub(super) fn tell(&mut self, what: Changed, about: &str) {
        self.count(what, 1);
        let about = about.trim();
        let end = about.char_indices().nth(MOST_CHARS);
        let text = about.get(..end.map_or(about.len(), |(at, _)| at));
        let Some(text) = text.filter(|text| !text.is_empty()) else {
            return;
        };
        let mut of_kind = self.told.iter_mut().filter(|told| told.what == what);
        if let Some(known) = of_kind.find(|told| told.text == text) {
            known.times += 1;
        } else if self.told.iter().filter(|told| told.what == what).count() < MOST_TOLD {
            let text = text.to_owned();
            self.told.push(Told {
                what,
                text,
                times: 1,
            });
        }
    }
}
