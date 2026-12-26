use std::thread;

use futures_util::FutureExt as _;

use super::*;

const NOTHING: Amounts = Amounts {
    account: 0,
    workspace: 0,
    all: 0,
};

fn somebody(workspace: WorkspaceId) -> Payer {
    let account = Some(UserId::generate());
    Payer { workspace, account }
}

fn account(payer: Payer) -> Owner {
    Owner::Account(payer.account.unwrap())
}

/// They take what they can, one after the other in small pieces, until nobody gets any more.
fn all_they_get(ledger: &Ledger, greedy: &[Payer], purpose: Purpose) -> Vec<Load> {
    let mut loads = Vec::new();
    loop {
        let before = loads.len();
        let taken = greedy.iter().map(|who| ledger.take(*who, purpose, 100));
        loads.extend(taken.filter_map(Result::ok));
        if loads.len() == before {
            return loads;
        }
    }
}

#[test]
fn whoever_comes_next_finds_as_much_as_any_of_the_greedy_have() {
    for number in [1, 2, 8, 100] {
        let ledger = Ledger::new(1_000_000);
        let home = WorkspaceId::generate();
        let greedy: Vec<_> = (0..number).map(|_| somebody(home)).collect();
        let loads = all_they_get(&ledger, &greedy, Purpose::Have);
        let one = ledger.taken(account(greedy[0]));
        let expected = 750_000 / (number + 1);
        assert!(one.abs_diff(expected) <= 200, "{number}: {one} each");
        let next = ledger.take(somebody(home), Purpose::Have, one - 200);
        assert!(next.is_ok(), "{number}: nothing is left");
        assert_eq!(
            ledger.take(greedy[0], Purpose::Have, 200).err(),
            Some(Shortage::OfAccount),
            "{number}"
        );
        drop((loads, next));
        assert!(ledger.lock().is_empty(), "nobody is remembered for nothing");
    }
}

#[test]
fn a_workspace_leaves_a_quarter_to_the_others() {
    let ledger = Ledger::new(1_000_000);
    let home = WorkspaceId::generate();
    let greedy: Vec<_> = (0..500).map(|_| somebody(home)).collect();
    let _loads = all_they_get(&ledger, &greedy, Purpose::Have);
    let theirs = ledger.taken(Owner::Workspace(home));
    assert!((740_000..=750_000).contains(&theirs), "{theirs}");
    let elsewhere = somebody(WorkspaceId::generate());
    ledger.take(elsewhere, Purpose::Have, 180_000).unwrap();
}

/// Mallory and her friends have filled the server with pages, and Ana has a large one herself.
#[test]
fn whoever_has_large_pages_can_still_write_when_the_server_is_full() {
    let ledger = Ledger::with_reserve(1_000_000);
    let home = WorkspaceId::generate();
    let ana = somebody(home);
    let _page = ledger.take(ana, Purpose::Have, 200_000).unwrap();
    let greedy: Vec<_> = (0..50).map(|_| somebody(home)).collect();
    let _pages = all_they_get(&ledger, &greedy, Purpose::Have);
    assert!(ledger.take(ana, Purpose::Have, 1_000).is_err());
    let _written = all_they_get(&ledger, &greedy, Purpose::Write);
    let _hers = ledger.take(ana, Purpose::Write, 1_000).unwrap();
    assert_eq!(ledger.taken(account(ana)), 201_000);
}

#[test]
fn what_is_refused_counts_for_nobody_and_says_whose_fault_it_is() {
    let ledger = Ledger::new(1_000);
    let home = WorkspaceId::generate();
    let (ana, ben) = (somebody(home), somebody(home));
    let first = ledger.take(ana, Purpose::Have, 300).unwrap();
    let refused = |who, amount| ledger.take(who, Purpose::Have, amount).err();
    assert_eq!(refused(ana, 400), Some(Shortage::OfAccount));
    assert_eq!(refused(ana, 1_000), Some(Shortage::OfAll));
    assert_eq!(refused(ben, 600), Some(Shortage::OfAll));
    assert_eq!(ledger.taken(Owner::All), 300);
    // Asking what would be if she gave it back changes nothing either.
    let going = Amounts {
        account: 300,
        workspace: 300,
        all: 300,
    };
    let would_fit = |going| ledger.would_fit(ana, Purpose::Have, 700, going);
    assert_eq!(would_fit(NOTHING), Err(Shortage::OfAccount));
    assert_eq!(would_fit(going), Ok(()));
    drop(first);
    ledger.take(ana, Purpose::Have, 700).unwrap();
    // The server itself is no account, and has no limit but the end.
    let server = Payer {
        workspace: home,
        account: None,
    };
    let all = ledger.take(server, Purpose::Have, 1_000).unwrap();
    assert_eq!(
        ledger.take(server, Purpose::Have, 1).err(),
        Some(Shortage::OfAll)
    );
    drop(all);
}

#[test]
fn what_is_weighed_counts_even_if_it_is_too_much_and_can_change_hands() {
    let ledger = Ledger::new(1_000);
    let home = WorkspaceId::generate();
    let (ana, ben) = (somebody(home), somebody(home));
    let mut load = ledger.weigh(ana.owners(Purpose::Have), 1_200);
    assert_eq!(ledger.taken(account(ana)), 1_200);
    assert!(ledger.take(ben, Purpose::Have, 1).is_err());
    let freed = ledger.freed();
    load.set(100);
    assert!(freed.now_or_never().is_some(), "nobody was told");
    let freed = ledger.freed();
    load.hand_over(ben.owners(Purpose::Have));
    assert!(freed.now_or_never().is_some(), "nobody was told");
    let taken = (ledger.taken(account(ana)), ledger.taken(account(ben)));
    assert_eq!((taken, ledger.taken(Owner::All)), ((0, 100), 100));
    assert_eq!(load.amount(), 100);
}

/// Many frames arrive at the same moment, each on a thread of its own.
#[test]
fn together_nobody_gets_past_the_end() {
    let ledger = Ledger::new(1_000);
    let home = WorkspaceId::generate();
    let greedy = || {
        let (ledger, ana) = (ledger.clone(), somebody(home));
        move || {
            let tries = 0..10_000;
            let loads = tries.filter_map(|_| ledger.take(ana, Purpose::Have, 1).ok());
            loads.collect::<Vec<_>>()
        }
    };
    let threads: Vec<_> = (0..8).map(|_| thread::spawn(greedy())).collect();
    let loads: Vec<_> = threads.into_iter().map(|one| one.join().unwrap()).collect();
    let all = loads.iter().flatten().count();
    assert_eq!(ledger.taken(Owner::All), all);
    assert!(all <= 750, "{all}");
}
