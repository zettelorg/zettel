//! What can happen to a tree, at random.

use proptest::prelude::*;
use zettel_api::AccessLevel;

/// Numbers are cut to what there is: one of the four people, a page, or one of the places, which are the
/// spaces and then the pages.
#[derive(Debug, Clone, Copy)]
pub(super) enum Step {
    Create {
        who: usize,
        place: usize,
    },
    Move {
        who: usize,
        page: usize,
        place: usize,
        agrees: bool,
    },
    Trash {
        who: usize,
        page: usize,
    },
    Restore {
        who: usize,
        page: usize,
        into: Option<usize>,
        agrees: bool,
    },
    Purge {
        who: usize,
        page: usize,
    },
    Duplicate {
        who: usize,
        page: usize,
        all: bool,
    },
    /// `None` takes somebody off the list.
    Grant {
        place: usize,
        to: usize,
        level: Option<AccessLevel>,
    },
    /// Leaves one person on a list that stands alone.
    Restrict {
        page: usize,
        to: usize,
    },
    Inherit {
        page: usize,
    },
}

/// The 60 steps of one case.
pub(super) fn steps() -> impl Strategy<Value = Vec<Step>> {
    let n = any::<usize>;
    let level = || prop::option::weighted(0.8, prop::sample::select(AccessLevel::ALL.to_vec()));
    let step = prop_oneof![
        5 => (n(), n()).prop_map(|(who, place)| Step::Create { who, place }),
        5 => (n(), n(), n(), prop::bool::weighted(0.7))
            .prop_map(|(who, page, place, agrees)| Step::Move { who, page, place, agrees }),
        3 => (n(), n()).prop_map(|(who, page)| Step::Trash { who, page }),
        4 => (n(), n(), prop::option::of(n()), prop::bool::weighted(0.7))
            .prop_map(|(who, page, into, agrees)| Step::Restore { who, page, into, agrees }),
        2 => (n(), n()).prop_map(|(who, page)| Step::Purge { who, page }),
        2 => (n(), n(), prop::bool::weighted(0.8)).prop_map(|(who, page, all)| Step::Duplicate { who, page, all }),
        3 => (n(), n(), level()).prop_map(|(place, to, level)| Step::Grant { place, to, level }),
        1 => (n(), n()).prop_map(|(page, to)| Step::Restrict { page, to }),
        1 => n().prop_map(|page| Step::Inherit { page }),
    ];
    prop::collection::vec(step, 60)
}
