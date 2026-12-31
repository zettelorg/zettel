//! What the properties of an export are called that belong to none of its databases. Two of them can have one name: a property of
//! the workspace, and one of a database that the export does not have, of which only an old value is left.

use std::collections::HashMap;

use unicode_normalization::UnicodeNormalization as _;
use zettel_api::{PageId, PropertyId};
use zettel_export::PropertyHead;

use super::sheets::FOR_A_TABLE;
use crate::foreign::Foreign;

/// What an export says of where a property belongs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Belongs {
    ToTheWorkspace,
    /// To a database that is not in the export, or whoever made it was not told.
    Elsewhere,
}

/// Whichever names a workspace could take for one, whatever their case, their accents and the width of their letters. It takes
/// more for one than a workspace does, never less.
fn key(name: &str) -> String {
    let name = name.nfkd().collect::<String>().to_uppercase();
    let name = name.to_lowercase();
    let plain = name.nfkd().filter(|c| !('\u{300}'..='\u{36f}').contains(c));
    plain.collect()
}

/// The properties that pages have values of, while the heads of the pages are read.
#[derive(Debug, Default)]
pub(super) struct Names(HashMap<Foreign<PropertyId>, (Belongs, String)>);

impl Names {
    /// Returns how much memory it takes from now on, about.
    pub(super) fn add(&mut self, property: &PropertyHead, belongs: Belongs) -> usize {
        let mut held = 0;
        let known = self.0.entry(Foreign::new(property.id));
        let known = known.or_insert_with(|| {
            let key = key(&property.name);
            held = FOR_A_TABLE + key.len();
            (belongs, key)
        });
        // One page can know more of it than another one.
        known.0 = known.0.min(belongs);
        held
    }

    /// Those that belong to no database of the export and not to its workspace, each with how many properties are to have its
    /// name before it: those of the workspace, and others like it, by their ids.
    pub(super) fn strays(
        self,
        of_databases: &HashMap<Foreign<PropertyId>, Foreign<PageId>>,
    ) -> HashMap<Foreign<PropertyId>, usize> {
        let mut all: Vec<_> = self.0.into_iter().collect();
        all.retain(|(id, _)| !of_databases.contains_key(id));
        all.sort_unstable_by(|(a, (of_a, _)), (b, (of_b, _))| {
            (of_a, a.get().0).cmp(&(of_b, b.get().0))
        });
        let mut called: HashMap<String, usize> = HashMap::new();
        let mut strays = HashMap::new();
        for (id, (belongs, key)) in all {
            let before = called.entry(key).or_default();
            if belongs == Belongs::Elsewhere {
                strays.insert(id, *before);
            }
            *before += 1;
        }
        strays
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    fn head(id: u128, name: &str) -> PropertyHead {
        PropertyHead {
            id: PropertyId(Uuid::from_u128(id)),
            name: name.to_owned(),
            home: None,
        }
    }

    #[test]
    fn a_stray_comes_after_those_of_the_workspace_with_its_name() {
        let mut names = Names::default();
        names.add(&head(1, "Status"), Belongs::Elsewhere);
        names.add(&head(2, "STÁTUS"), Belongs::Elsewhere);
        names.add(&head(3, "Ｓtatus"), Belongs::Elsewhere);
        names.add(&head(4, "Straße"), Belongs::Elsewhere);
        names.add(&head(5, "STRASSE"), Belongs::ToTheWorkspace);
        // Another page knows where it belongs.
        names.add(&head(3, "Ｓtatus"), Belongs::ToTheWorkspace);
        names.add(&head(6, "Status"), Belongs::Elsewhere);
        let own = Foreign::new(PropertyId(Uuid::from_u128(6)));
        let garden = Foreign::new(PageId(Uuid::from_u128(9)));
        let strays = names.strays(&HashMap::from([(own, garden)]));
        let of = |id| {
            strays
                .get(&Foreign::new(PropertyId(Uuid::from_u128(id))))
                .copied()
        };
        assert_eq!(
            [1, 2, 3, 4, 5, 6].map(of),
            [Some(1), Some(2), None, Some(1), None, None]
        );
    }
}
