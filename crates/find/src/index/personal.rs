//! What the person who searches has to do with the pages.

use std::collections::{BTreeMap, BTreeSet};

use crate::score::{Authorship, Days, Favourite, Standing, Visits};

/// Visits and favourites, by the numbers of the rows. Rows that do not exist (yet) do no harm.
#[derive(Debug, Default)]
pub(super) struct Personal {
    visits: BTreeMap<u32, Visits>,
    favourites: BTreeSet<u32>,
}

impl Personal {
    pub(super) fn new(
        recent: impl IntoIterator<Item = (u32, Visits)>,
        favourites: impl IntoIterator<Item = u32>,
    ) -> Self {
        // Added one by one: collecting sorts them first, and that code would only make the file for the
        // browser larger.
        let mut personal = Self::default();
        for (number, visits) in recent {
            personal.visits.insert(number, visits);
        }
        for number in favourites {
            personal.favourites.insert(number);
        }
        personal
    }

    /// Where a page stands for this person. Who made it and how deep it is are not known here.
    pub(super) fn standing(&self, number: u32, age: Days) -> Standing {
        Standing {
            age,
            visits: self.visits.get(&number).copied(),
            favourite: if self.favourites.contains(&number) {
                Favourite::Yes
            } else {
                Favourite::No
            },
            author: Authorship::Unknown,
            depth: 0,
        }
    }
}
