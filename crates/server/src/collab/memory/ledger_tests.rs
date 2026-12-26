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
    let need = ledger.need(&ana.into(), Purpose::Have, 700);
    let would_fit = |going| ledger.would_fit(need, going);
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
fn what_is_weighed_counts_even_if_it_is_too_much() {
    let ledger = Ledger::new(1_000);
    let home = WorkspaceId::generate();
    let (ana, ben) = (somebody(home), somebody(home));
    let mut load = ledger.weigh(ana.owners(Purpose::Have), 1_200);
    assert_eq!(ledger.taken(account(ana)), 1_200);
    assert!(ledger.take(ben, Purpose::Have, 1).is_err());
    let freed = ledger.freed();
    load.set(100);
    assert!(freed.now_or_never().is_some(), "nobody was told");
}

#[test]
fn what_many_share_counts_for_each_of_them_in_even_parts() {
    let ledger = Ledger::new(1_000_000);
    let home = WorkspaceId::generate();
    let team: Vec<_> = (0..10).map(|_| UserId::generate()).collect();
    let party = |accounts: &[UserId]| Party {
        workspace: home,
        accounts: accounts.to_vec(),
    };
    let of = |who: UserId| ledger.taken(Owner::Account(who));
    let own = Payer {
        workspace: home,
        account: Some(team[0]),
    };
    let _own = ledger.take(own, Purpose::Have, 5_000).unwrap();
    let mut load = ledger
        .take_among(&party(&team), Purpose::Have, 30_000)
        .unwrap();
    // Whoever has something of their own has more with a page of others, and not less.
    assert_eq!((of(team[0]), of(team[1])), (8_000, 3_000));
    assert_eq!(ledger.taken(Owner::All), 35_000);
    assert_eq!(ledger.taken(Owner::Workspace(home)), 35_000);
    // Whoever stays has no more than if they had opened it alone.
    let freed = ledger.freed();
    load.share_among(&team[1..3]);
    assert!(freed.now_or_never().is_some(), "nobody was told");
    assert_eq!((of(team[0]), of(team[1]), of(team[3])), (5_000, 15_000, 0));
    load.set(10_000);
    assert_eq!((of(team[2]), ledger.taken(Owner::All)), (5_000, 15_000));
    assert!(load.grow_to(home, 20_000));
    assert_eq!((of(team[2]), load.amount()), (10_000, 20_000));
    assert!(!load.grow_to(home, 900_000));
    assert_eq!((of(team[2]), load.amount()), (10_000, 20_000));
    drop((load, _own));
    assert!(ledger.lock().is_empty());
}

/// Whoever has much already keeps nobody from the page that they all wait for, and together they get no more than there
/// is for one who has nothing.
#[test]
fn a_party_gets_what_the_least_of_them_would_get() {
    let ledger = Ledger::new(1_000_000);
    let home = WorkspaceId::generate();
    let greedy: Vec<_> = (0..4).map(|_| somebody(home)).collect();
    let _loads = all_they_get(&ledger, &greedy, Purpose::Have);
    let mut accounts = vec![greedy[0].account.unwrap()];
    // 150,000 are left.
    let take = |accounts: &[UserId], amount| {
        let party = Party {
            workspace: home,
            accounts: accounts.to_vec(),
        };
        ledger.take_among(&party, Purpose::Have, amount).err()
    };
    assert_eq!(take(&accounts, 140_000), Some(Shortage::OfAccount));
    accounts.extend((0..9).map(|_| UserId::generate()));
    assert_eq!(take(&accounts, 140_000), None);
    assert_eq!(take(&accounts, 160_000), Some(Shortage::OfAll));
}

#[test]
fn the_most_for_one_page_is_what_an_empty_ledger_gives() {
    let ledger = Ledger::with_reserve(1_000_000);
    let ana = somebody(WorkspaceId::generate());
    let most = ledger.most();
    assert!(!ledger.has_room(ana, Purpose::Have, most + 1));
    ledger.take(ana, Purpose::Have, most).unwrap();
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
