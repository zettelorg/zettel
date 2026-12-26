//! Who goes, so that somebody else gets something.

use std::time::Instant;

use std::collections::HashMap;

use zettel_api::UserId;

use super::ledger::Amounts;

/// Somebody who could go.
#[derive(Debug)]
pub(in crate::collab) struct Candidate<T> {
    pub(in crate::collab) who: T,
    /// Since when it has been of no use.
    pub(in crate::collab) since: Instant,
    /// What whoever is waiting gets from it. 0 where they have nothing in common.
    pub(in crate::collab) amounts: Amounts,
    pub(in crate::collab) is_going: bool,
}

impl<T> Candidate<T> {
    /// First what the same account has, then the same workspace, and then everybody.
    fn distance(&self) -> u8 {
        match self.amounts {
            Amounts { account: 1.., .. } => 0,
            Amounts { workspace: 1.., .. } => 1,
            Amounts { .. } => 2,
        }
    }
}

/// Those that have to go so that it `fits`, with those that are going already. The ones that have been of no use
/// longest go first, and no more than it takes. `None`: not even all of them would be enough, so nobody goes.
pub(super) fn who_goes<T>(
    mut candidates: Vec<Candidate<T>>,
    fits: impl Fn(Amounts) -> bool,
) -> Option<Vec<T>> {
    candidates.sort_by_key(|one| (!one.is_going, one.distance(), one.since));
    let mut going = Amounts::default();
    let mut chosen = Vec::new();
    let mut candidates = candidates.into_iter().peekable();
    // Whoever is on the way out counts first, or too many would go when several people wait.
    while candidates.peek().is_some_and(|one| one.is_going) || !fits(going) {
        let one = candidates.next()?;
        going.add(one.amounts);
        if !one.is_going {
            chosen.push(one.who);
        }
    }
    Some(chosen)
}

/// A page that people have open.
#[derive(Debug)]
pub(in crate::collab) struct Occupied<T> {
    pub(in crate::collab) who: T,
    pub(in crate::collab) amounts: Amounts,
    /// How much of it each account has.
    pub(in crate::collab) parts: HashMap<UserId, usize>,
    pub(in crate::collab) is_going: bool,
}

/// Those that have to be closed so that it `fits`, although people have them open, each with the account because of
/// which it is. That is always the one that has most, only while that is `at_least` so much, and it loses the page of
/// which it has the largest part. `None`: that would not be enough.
pub(super) fn who_is_closed<T>(
    mut pages: Vec<Occupied<T>>,
    mut accounts: HashMap<UserId, usize>,
    at_least: usize,
    fits: impl Fn(Amounts) -> bool,
) -> Option<Vec<(T, UserId)>> {
    let mut going = Amounts::default();
    pages
        .iter()
        .filter(|page| page.is_going)
        .for_each(|page| going.add(page.amounts));
    pages.retain(|page| !page.is_going);
    let mut closed = Vec::new();
    while !fits(going) {
        let rich = accounts.iter().filter(|(_, amount)| **amount >= at_least);
        let who = rich
            .max_by_key(|(_, amount)| **amount)
            .map(|(who, _)| *who)?;
        let parts = pages.iter().map(|page| page.parts.get(&who));
        let theirs = parts
            .enumerate()
            .filter_map(|(at, part)| Some((*part?, at)));
        let Some((_, at)) = theirs.max() else {
            // What they have is on its way into a page or out of it, and cannot be closed.
            accounts.remove(&who);
            continue;
        };
        let page = pages.swap_remove(at);
        for (who, part) in &page.parts {
            if let Some(amount) = accounts.get_mut(who) {
                *amount = amount.saturating_sub(*part);
            }
        }
        going.add(page.amounts);
        closed.push((page.who, who));
    }
    Some(closed)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn candidate(who: &'static str, seconds: u64, common: u8) -> Candidate<&'static str> {
        let amount = |from: u8| if common >= from { 10 } else { 0 };
        Candidate {
            who,
            since: Instant::now() - Duration::from_secs(seconds),
            amounts: Amounts {
                account: amount(2),
                workspace: amount(1),
                all: 10,
            },
            is_going: false,
        }
    }

    fn all() -> Vec<Candidate<&'static str>> {
        vec![
            candidate("anybody's, old", 90, 0),
            candidate("hers, new", 1, 2),
            candidate("a colleague's, new", 2, 1),
            candidate("hers, old", 50, 2),
            candidate("a colleague's, old", 70, 1),
        ]
    }

    #[test]
    fn her_own_go_first_and_no_more_than_it_takes() {
        let order = [
            "hers, old",
            "hers, new",
            "a colleague's, old",
            "a colleague's, new",
            "anybody's, old",
        ];
        for number in 0..=order.len() {
            let gone = who_goes(all(), |going| going.all >= number * 10);
            assert_eq!(gone.as_deref(), Some(&order[..number]));
        }
        assert_eq!(who_goes(all(), |_| false), None, "in vain");
    }

    #[test]
    fn the_largest_page_of_whoever_has_most_is_closed_until_nobody_has_much_more() {
        let (ana, mallory) = (UserId::generate(), UserId::generate());
        let page = |who, holder, part| Occupied {
            who,
            amounts: Amounts {
                all: part + 1,
                ..Amounts::default()
            },
            parts: HashMap::from([(holder, part)]),
            is_going: false,
        };
        let pages = || {
            vec![
                page("his, large", mallory, 50),
                page("hers, large", ana, 60),
                page("his, small", mallory, 30),
                page("his, tiny", mallory, 20),
            ]
        };
        let accounts = || HashMap::from([(ana, 60), (mallory, 100)]);
        let closed = |needs, at_least| {
            let closed = who_is_closed(pages(), accounts(), at_least, |going| going.all >= needs);
            closed.map(|pages| pages.into_iter().map(|(who, _)| who).collect::<Vec<_>>())
        };
        assert_eq!(closed(0, 0), Some(vec![]));
        assert_eq!(closed(40, 40), Some(vec!["his, large"]));
        assert_eq!(closed(80, 40), Some(vec!["his, large", "hers, large"]));
        assert_eq!(
            closed(120, 50),
            Some(vec!["his, large", "hers, large", "his, small"])
        );
        assert_eq!(closed(120, 51), None, "he has no more than is asked for");
        let mut going = pages();
        going[1].is_going = true;
        let closed = who_is_closed(going, accounts(), 40, |going| going.all >= 60);
        assert_eq!(closed, Some(vec![]));
    }

    /// It is the largest of all, and each of them has little of it.
    #[test]
    fn the_page_of_a_team_stays_while_somebody_has_more_for_themselves() {
        let team: Vec<_> = (0..10).map(|_| UserId::generate()).collect();
        let (ana, ben) = (UserId::generate(), team[0]);
        let page = |who, parts: HashMap<UserId, usize>| Occupied {
            who,
            amounts: Amounts {
                all: parts.values().sum(),
                ..Amounts::default()
            },
            parts,
            is_going: false,
        };
        let pages = || {
            vec![
                page("the team's", team.iter().map(|who| (*who, 10)).collect()),
                page("hers", HashMap::from([(ana, 40)])),
                page("his own", HashMap::from([(ben, 35)])),
            ]
        };
        let closed = |needs| {
            let mut accounts = HashMap::from([(ana, 40)]);
            accounts.extend(team.iter().map(|who| (*who, 10)));
            // Nobody gets small by being on a large page with others: it is more, and not less.
            accounts.insert(ben, 45);
            who_is_closed(pages(), accounts, 10, |going| going.all >= needs)
        };
        assert_eq!(closed(30), Some(vec![("his own", ben)]));
        assert_eq!(closed(70), Some(vec![("his own", ben), ("hers", ana)]));
        let all = closed(100).unwrap();
        assert_eq!(all.last().map(|(who, _)| *who), Some("the team's"));
    }

    #[test]
    fn whoever_is_going_already_counts() {
        let mut all = all();
        all[0].is_going = true;
        let gone = who_goes(all, |going| going.all >= 20);
        assert_eq!(gone, Some(vec!["hers, old"]));
    }
}
