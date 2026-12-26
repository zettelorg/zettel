use super::*;

const RATE: Rate = Rate {
    size: 3,
    refill: Duration::from_secs(10),
};

fn seconds(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn ip(ip: &str) -> Option<IpAddr> {
    Some(ip.parse().unwrap())
}

/// How long `limit` makes `address` wait now. An attempt that it lets through is counted.
fn wait(limit: &PerNetwork<()>, address: &str, now: Instant) -> Option<Duration> {
    match limit.attempt(ip(address), &(), now) {
        Ok(_counted) => None,
        Err(AppError::RateLimited { wait }) => Some(wait),
        Err(other) => panic!("{other}"),
    }
}

#[test]
fn after_the_last_attempt_one_comes_back_at_a_time() {
    let buckets = Buckets::new(RATE);
    let now = Instant::now();
    for _ in 0..RATE.size {
        assert_eq!(buckets.take(&"ana", now), Ok(()));
    }
    assert_eq!(buckets.take(&"ana", now), Err(seconds(10)));
    assert_eq!(buckets.take(&"ben", now), Ok(()), "somebody else");
    // Being refused does not make the wait longer.
    assert_eq!(buckets.take(&"ana", now + seconds(4)), Err(seconds(6)));
    assert_eq!(buckets.take(&"ana", now + seconds(10)), Ok(()));
    assert_eq!(buckets.take(&"ana", now + seconds(10)), Err(seconds(10)));
    // A long time later it is full, and not fuller than that.
    let later = now + seconds(1000);
    for _ in 0..RATE.size {
        assert_eq!(buckets.take(&"ana", later), Ok(()));
    }
    assert_eq!(buckets.take(&"ana", later), Err(seconds(10)));
}

#[test]
fn the_31st_attempt_of_an_address_has_to_wait_ten_seconds() {
    let limits = Limits::default();
    let now = Instant::now();
    for _ in 0..30 {
        assert_eq!(wait(&limits.links, "192.0.2.1", now), None);
    }
    assert_eq!(wait(&limits.links, "192.0.2.1", now), Some(seconds(10)));
    assert_eq!(wait(&limits.links, "192.0.2.2", now), None);
}

#[test]
fn an_attempt_that_succeeds_does_not_count() {
    let limits = Limits::default();
    let ana = UserId::generate();
    for _ in 0..9 {
        limits.own_password(ana).unwrap();
    }
    for _ in 0..20 {
        limits.own_password(ana).unwrap().does_not_count();
    }
    limits.own_password(ana).unwrap();
    let refused = limits.own_password(ana);
    assert!(
        matches!(refused, Err(AppError::RateLimited { wait }) if wait <= seconds(90)),
        "{refused:?}"
    );
}

#[test]
fn a_token_has_600_requests_and_60_changes_and_gets_them_back_one_by_one() {
    let limits = Limits::default();
    let (token, other) = (ApiTokenId::generate(), ApiTokenId::generate());
    let now = Instant::now();
    for (buckets, size, wait) in [
        (&limits.tokens, 600, Duration::from_millis(50)),
        (&limits.changes_by_ai, 60, seconds(10)),
    ] {
        for _ in 0..size {
            assert_eq!(buckets.take(&token, now), Ok(()));
        }
        assert_eq!(buckets.take(&token, now), Err(wait));
        assert_eq!(buckets.take(&other, now), Ok(()));
        assert_eq!(buckets.take(&token, now + wait), Ok(()));
        assert_eq!(buckets.take(&token, now + wait), Err(wait));
    }
}

/// To find out what a change does costs none of them, as long as nobody does only that.
#[test]
fn as_many_rehearsals_as_changes_are_free() {
    let limits = Limits::default();
    let token = ApiTokenId::generate();
    for _ in 0..60 {
        limits.change_by_ai(token).unwrap();
        limits.was_a_rehearsal(token);
    }
    for _ in 0..60 {
        limits.change_by_ai(token).unwrap();
    }
    limits.was_a_rehearsal(token);
    assert!(limits.change_by_ai(token).is_err());
}

#[test]
fn success_never_gives_more_than_a_full_bucket() {
    let buckets = Buckets::new(RATE);
    let now = Instant::now();
    buckets.take(&"ana", now).unwrap();
    for _ in 0..5 {
        buckets.give_back(&"ana");
    }
    for _ in 0..RATE.size {
        assert_eq!(buckets.take(&"ana", now), Ok(()));
    }
    assert_eq!(buckets.take(&"ana", now), Err(seconds(10)));
}

#[test]
fn many_keys_do_not_fill_the_memory_or_free_the_worst() {
    let buckets = Buckets::new(RATE);
    let now = Instant::now();
    for _ in 0..RATE.size {
        buckets.take(&0, now).unwrap();
    }
    for key in 1..MAX_KEYS + 500 {
        assert_eq!(buckets.take(&key, now), Ok(()));
    }
    assert_eq!(buckets.lock().len(), MAX_KEYS);
    assert_eq!(buckets.take(&0, now), Err(seconds(10)), "it was forgotten");
    // Full buckets say nothing, so all of them go.
    buckets.take(&(2 * MAX_KEYS), now + seconds(100)).unwrap();
    assert_eq!(buckets.lock().len(), 1);
}

#[test]
fn neighbours_share_an_address() {
    let around = |address| {
        let networks = Network::around(ip(address));
        networks.map(|(_, network)| network).collect::<Vec<_>>()
    };
    assert_eq!(around("::ffff:10.0.0.1"), around("10.0.0.1"));
    assert_ne!(around("10.0.0.1"), around("10.0.0.2"));
    assert_eq!(around("10.0.0.1").len(), 1);
    assert_eq!(Network::around(None).count(), 1);
    let here = around("2001:db8:1:2ff::1");
    for (place, inside, outside) in [
        (0, "2001:db8:1:2ff:ffff::9", "2001:db8:1:2fe::1"),
        (1, "2001:db8:1:200::1", "2001:db8:1:300::1"),
        (2, "2001:db8:1:ffff::1", "2001:db8:2:2ff::1"),
    ] {
        assert_eq!(around(inside)[place], here[place], "{inside}");
        assert_ne!(around(outside)[place], here[place], "{outside}");
    }
    let first = around("2001:db8:1::");
    assert!(first[0] != first[1] && first[1] != first[2], "{first:?}");
}

/// Whoever has many /64 must not get the attempts of each.
#[test]
fn a_wide_network_has_a_limit_of_its_own() {
    let now = Instant::now();
    for (networks, expected) in [
        // In one /56, in one /48, and all over a /32.
        (
            (0..256)
                .map(|n| format!("2001:db8:1:{n:x}::1"))
                .collect::<Vec<_>>(),
            60,
        ),
        (
            (0..256).map(|n| format!("2001:db8:1:{n:x}00::1")).collect(),
            120,
        ),
        (
            (0..256).map(|n| format!("2001:db8:{n:x}::1")).collect(),
            7680,
        ),
    ] {
        let limits = Limits::default();
        let mut let_through = 0;
        for _ in 0..40 {
            for address in &networks {
                let_through += u32::from(wait(&limits.logins, address, now).is_none());
            }
        }
        assert_eq!(let_through, expected);
        if expected < 7680 {
            // One comes back every 10 seconds, however wide the network is.
            let first = &networks[0];
            let later = now + seconds(10);
            assert_eq!(wait(&limits.logins, first, later), None);
            assert_eq!(wait(&limits.logins, first, later), Some(seconds(10)));
        }
    }
}

#[test]
fn whoever_goes_on_trying_uses_up_nothing_of_the_neighbours() {
    let limits = Limits::default();
    let now = Instant::now();
    for _ in 0..500 {
        wait(&limits.links, "2001:db8:1:1::1", now);
    }
    for _ in 0..30 {
        assert_eq!(wait(&limits.links, "2001:db8:1:2::1", now), None);
    }
}

#[test]
fn an_account_is_counted_per_network_and_the_network_too() {
    let limits = Limits::default();
    let email = |n: u32| EmailAddress::try_from(format!("a{n}@example.org")).unwrap();
    let tries = |address: &str, account| limits.login(ip(address), &email(account)).is_ok();
    for _ in 0..10 {
        assert!(tries("192.0.2.1", 1));
    }
    assert!(!tries("192.0.2.1", 1));
    assert!(tries("192.0.2.2", 1));
    // 11 are used, and the refused one counts for the address as well.
    for n in 0..19 {
        assert!(tries("192.0.2.1", 100 + n));
    }
    assert!(!tries("192.0.2.1", 200));

    // One account from many networks: 20 attempts in a /56, and 40 in a /48.
    let in_56 = |n: u32| format!("2001:db8:1:{n:x}::1");
    let in_48 = |n: u32| format!("2001:db8:2:{n:x}00::1");
    let let_through = |address: fn(u32) -> String| {
        let through = (0..100).filter(|n| tries(&address(*n), 1));
        through.count()
    };
    assert_eq!(let_through(in_56), 20);
    assert_eq!(let_through(in_48), 40);
}

/// The paths are written down twice, here and at the handlers.
#[test]
fn every_limited_route_exists() {
    let document = serde_json::to_value(crate::document()).unwrap();
    for (method, path) in LINK_ROUTES {
        let method = method.as_str().to_lowercase();
        assert!(document["paths"][path][method].is_object(), "{path}");
    }
}
