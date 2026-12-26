use super::*;

const MIB: usize = 1 << 20;

fn budgets() -> Budgets {
    Budgets::new(Ledger::new(100 * MIB), SOCKETS)
}

fn payer(workspace: WorkspaceId, user: UserId) -> Payer {
    let account = Some(user);
    Payer { workspace, account }
}

fn places(
    budgets: &Budgets,
    wanted: usize,
    next: impl Fn(usize) -> (WorkspaceId, PageId, UserId),
) -> Vec<Place> {
    let mut places = Vec::new();
    for number in 0..wanted {
        let (workspace, page, user) = next(number);
        let Ok(place) = budgets.place(payer(workspace, user), page) else {
            break;
        };
        places.push(place);
    }
    places
}

#[test]
fn neither_an_account_nor_a_page_nor_a_workspace_takes_every_place() {
    let budgets = budgets();
    let (home, office) = (WorkspaceId::generate(), WorkspaceId::generate());
    let (ana, page) = (UserId::generate(), PageId::generate());
    let on_page = places(&budgets, 100, |_| (home, page, ana));
    assert_eq!(on_page.len(), SOCKETS_OF_ACCOUNT_ON_PAGE);
    let elsewhere = places(&budgets, 100, |_| (home, PageId::generate(), ana));
    assert_eq!(on_page.len() + elsewhere.len(), SOCKETS_OF_ACCOUNT);
    let visitors = places(&budgets, SOCKETS, |_| (home, page, UserId::generate()));
    assert_eq!(on_page.len() + visitors.len(), SOCKETS_ON_PAGE);
    let refused = |page, user| budgets.place(payer(home, user), page).err();
    assert_eq!(refused(page, UserId::generate()), Some(NoPlace::OnPage));
    assert_eq!(refused(PageId::generate(), ana), Some(NoPlace::OfAccount));
    drop((on_page, elsewhere, visitors));

    let everybody = |workspace| move |_| (workspace, PageId::generate(), UserId::generate());
    let at_home = places(&budgets, SOCKETS, everybody(home));
    assert!(
        (2_990..=3_000).contains(&at_home.len()),
        "{}",
        at_home.len()
    );
    let in_the_office = places(&budgets, SOCKETS, everybody(office));
    assert!(in_the_office.len() > 700, "{}", in_the_office.len());
}

#[test]
fn whoever_finds_no_place_is_told_so_as_long_as_not_too_many_are() {
    let budgets = budgets();
    let home = WorkspaceId::generate();
    let ana = payer(home, UserId::generate());
    let mut told = Vec::new();
    while let Some(place) = budgets.refusal(ana) {
        told.push(place);
    }
    assert_eq!(told.len(), REFUSALS_OF_ACCOUNT);
    told.pop();
    told.push(budgets.refusal(ana).unwrap());
    let everybody = || payer(home, UserId::generate());
    while let Some(place) = budgets.refusal(everybody()) {
        told.push(place);
    }
    assert_eq!(told.len(), REFUSALS);
}

#[test]
fn the_third_fault_pauses_an_account_for_200_seconds_everywhere() {
    let budgets = budgets();
    let (ana, ben) = (UserId::generate(), UserId::generate());
    let (page, now) = (PageId::generate(), Instant::now());
    let changes = budgets.changes();
    for _ in 0..2 {
        budgets.strike(ana, now);
        assert_eq!(
            budgets.allowance(ana, page, now),
            (Allowance::Everything, None)
        );
    }
    assert!(!changes.has_changed().unwrap());
    budgets.strike(ana, now);
    assert!(
        changes.has_changed().unwrap(),
        "her other pages do not hear of it"
    );
    let until = now + Duration::from_secs(200);
    assert_eq!(
        budgets.allowance(ana, page, now),
        (Allowance::Reading, Some(until))
    );
    assert_eq!(budgets.allowance(ben, page, now).0, Allowance::Everything);
    assert_eq!(budgets.allowance(ana, page, until).0, Allowance::Everything);
    budgets.strike(ana, until);
    assert_eq!(budgets.allowance(ana, page, until).0, Allowance::Reading);
}

#[test]
fn new_client_ids_run_out_on_one_page_only() {
    let budgets = budgets();
    let ana = UserId::generate();
    let (page, other, now) = (PageId::generate(), PageId::generate(), Instant::now());
    for _ in 0..300 {
        assert_eq!(budgets.allowance(ana, page, now).0, Allowance::Everything);
        budgets.new_client(ana, page, now);
    }
    let until = now + Duration::from_secs(60);
    let expected = (Allowance::KnownClients, Some(until));
    assert_eq!(budgets.allowance(ana, page, now), expected);
    assert_eq!(budgets.allowance(ana, other, now).0, Allowance::Everything);
    assert_eq!(budgets.allowance(ana, page, until).0, Allowance::Everything);
}

/// The numbers of the table in the design, in the time that they take to come back.
#[test]
fn logs_and_repeats_come_back_as_promised() {
    let budgets = budgets();
    let (ana, now) = (UserId::generate(), Instant::now());
    assert!(budgets.log(ana, 256 << 10, now));
    assert!(!budgets.log(ana, 1, now));
    assert!(!budgets.may_send(ana, now));
    let hour = now + Duration::from_secs(3_600);
    assert!(budgets.may_send(ana, hour));
    let back = (0..)
        .take_while(|_| budgets.log(ana, 1 << 10, hour))
        .count();
    assert_eq!(back, 64, "MiB in an hour");

    let ben = UserId::generate();
    assert!(budgets.repeat(ben, 256 * MIB, now));
    assert!(!budgets.repeat(ben, 1, now));
    assert!(!budgets.may_send(ben, now));
    let minute = now + Duration::from_secs(60);
    let back = (0..)
        .take_while(|_| budgets.repeat(ben, MIB, minute))
        .count();
    assert_eq!(back, 64, "MiB in a minute");
}
