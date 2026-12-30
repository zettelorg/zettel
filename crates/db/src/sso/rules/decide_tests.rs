use super::*;

/// `family=home:member:follow`, without the workspace.
fn rule(text: &str) -> GroupRule {
    let given = given(text);
    GroupRule {
        group: given.group,
        workspace: "home".to_owned().try_into().unwrap(),
        role: given.role,
        effect: given.effect,
    }
}

/// `family:member` or `family:member:follow`.
fn given(text: &str) -> Given {
    let mut words = text.split(':');
    Given {
        group: words.next().unwrap().to_owned(),
        role: InviteRole::try_from(words.next().unwrap()).unwrap(),
        effect: words.next().map_or(GroupEffect::Add, |word| {
            GroupEffect::try_from(word).unwrap()
        }),
    }
}

fn all_given(list: &str) -> Vec<Given> {
    list.split_whitespace().map(given).collect()
}

/// `stranger`, `hand`, or a role and what rules gave: `member family:member:follow`.
fn standing(text: &str) -> Standing {
    match text {
        "stranger" => Standing::Stranger,
        "hand" => Standing::ByHand,
        text => {
            let (role, list) = text.split_once(' ').unwrap();
            Standing::ByRules(WorkspaceRole::try_from(role).unwrap(), all_given(list))
        }
    }
}

fn list(given: &[Given]) -> String {
    let given = given.iter().map(|given| {
        let follows = match given.effect {
            GroupEffect::Add => "",
            GroupEffect::Follow => ":follow",
        };
        format!(" {}:{}{follows}", given.group, given.role.as_str())
    });
    given.collect()
}

fn told(step: &Step) -> String {
    match step {
        Step::Nothing => "nothing".to_owned(),
        Step::Join(given) => format!("join{}", list(given)),
        Step::Give(given, None) => format!("give{}", list(given)),
        Step::Give(given, Some(new)) => format!("give{} as {}", list(given), new.role.as_str()),
        Step::TakeOut(last) => format!("take out{}", list(std::slice::from_ref(last))),
    }
}

/// `groups` in one text, as the provider writes them.
fn step(stands: &str, rules: &str, groups: &[&str]) -> String {
    let rules: Vec<GroupRule> = rules.split_whitespace().map(rule).collect();
    let rules: Vec<&GroupRule> = rules.iter().collect();
    let groups: Vec<String> = groups.iter().map(|&group| group.to_owned()).collect();
    told(&decide(
        &standing(stands),
        &rules,
        KnownGroups::new(&groups),
    ))
}

fn check(cases: &[(&str, &str, &[&str], &str)]) {
    for (stands, rules, groups, expected) in cases {
        let what = format!("{stands:?} in {groups:?} by {rules:?}");
        assert_eq!(step(stands, rules, groups), *expected, "{what}");
    }
}

#[test]
fn a_rule_lets_in_whoever_is_in_its_group() {
    let two = "family:member parents:admin:follow";
    check(&[
        ("stranger", two, &["others"], "nothing"),
        ("stranger", two, &["family"], "join family:member"),
        (
            "stranger",
            two,
            &["parents", "family"],
            "join family:member parents:admin:follow",
        ),
        ("stranger", "*:guest", &["others"], "join *:guest"),
        ("stranger", "", &["family"], "nothing"),
    ]);
}

/// As it was before a rule could follow its group.
#[test]
fn a_rule_that_only_adds_changes_nothing_for_whoever_is_in() {
    let rules = "family:member parents:admin *:guest";
    // The last ones have stepped down, or were let in by a rule that is gone or that followed its group then.
    for stands in [
        "hand",
        "guest *:guest",
        "member family:member",
        "member parents:admin",
        "guest family:member parents:admin",
        "guest old:admin",
    ] {
        for groups in [&["parents"][..], &["family", "parents"], &["others"]] {
            assert_eq!(
                step(stands, rules, groups),
                "nothing",
                "{stands} {groups:?}"
            );
        }
    }
}

#[test]
fn a_rule_that_follows_takes_back_what_it_gave_and_no_more() {
    let rules = "family:member parents:admin:follow *:guest";
    check(&[
        // Still in it.
        ("admin parents:admin:follow", rules, &["parents"], "nothing"),
        // What another rule gave stays.
        (
            "admin family:member parents:admin:follow",
            rules,
            &["others"],
            "give family:member as member",
        ),
        // Nothing is left of it, but another rule would let them in now.
        (
            "admin parents:admin:follow",
            rules,
            &["family"],
            "give *:guest family:member as member",
        ),
        // It gives no more than they had, although it would let a stranger in as an admin.
        (
            "member kids:member:follow",
            "kids:member:follow parents:admin",
            &["parents"],
            "give parents:member",
        ),
        (
            "admin parents:admin:follow",
            "parents:admin:follow",
            &["others"],
            "take out parents:admin:follow",
        ),
        ("hand", "parents:admin:follow", &["others"], "nothing"),
        ("hand", "parents:admin:follow", &["parents"], "nothing"),
    ]);
}

#[test]
fn the_role_is_the_highest_that_is_given_now() {
    let rules = "family:member:follow parents:admin:follow *:guest";
    check(&[
        (
            "guest *:guest",
            rules,
            &["family"],
            "give *:guest family:member:follow as member",
        ),
        (
            "member *:guest family:member:follow",
            rules,
            &["family", "parents"],
            "give *:guest family:member:follow parents:admin:follow as admin",
        ),
        (
            "member *:guest family:member:follow",
            rules,
            &["others"],
            "give *:guest as guest",
        ),
        // The rule gives another role than it did.
        (
            "member family:member:follow",
            "family:guest:follow",
            &["family"],
            "give family:guest:follow as guest",
        ),
        // They have changed their own role.
        (
            "guest family:member:follow",
            "family:member:follow",
            &["family"],
            "give family:member:follow as member",
        ),
        // The same, with a rule that only adds: it does not count, and the others give their own role.
        (
            "guest parents:admin",
            "parents:admin family:member:follow",
            &["family", "parents"],
            "give family:member:follow parents:admin as member",
        ),
        (
            "member parents:admin",
            "parents:admin family:guest:follow",
            &["family", "parents"],
            "give family:guest:follow parents:admin",
        ),
    ]);
    assert_eq!(
        highest(&all_given("a:guest b:admin c:admin"))
            .unwrap()
            .group,
        "b"
    );
}

/// The provider is set up wrongly, or says nothing about groups: nobody loses anything.
#[test]
fn without_a_group_nothing_is_taken_and_nothing_changes() {
    let rules = "family:member:follow parents:admin:follow *:guest:follow";
    for none in [&[][..], &[""], &[" ", ""]] {
        check(&[
            ("member family:member:follow", rules, none, "nothing"),
            (
                "admin family:member:follow parents:admin:follow",
                "family:member:follow",
                none,
                "nothing",
            ),
            ("guest family:guest", rules, none, "nothing"),
            // Everyone is everyone all the same.
            ("stranger", rules, none, "join *:guest:follow"),
            ("stranger", "family:member:follow", none, "nothing"),
        ]);
    }
}

#[test]
fn a_name_that_only_looks_the_same_is_another_group() {
    for other in [
        "Family",
        "FAMILY",
        "family ",
        " family",
        "famil",
        "family2",
        "fam\u{131}ly",
        "f\u{430}mily",
        "family\u{200b}",
        "*",
    ] {
        check(&[
            ("stranger", "family:member:follow", &[other], "nothing"),
            (
                "member family:member:follow",
                "family:member:follow",
                &[other],
                "take out family:member:follow",
            ),
        ]);
    }
    // The same word in two spellings, as one letter and as two.
    let (one, two) = ("caf\u{e9}", "cafe\u{301}");
    let rule = format!("{one}:member:follow");
    assert_eq!(step("stranger", &rule, &[two]), "nothing");
    assert_eq!(step("stranger", &rule, &[one]), format!("join {rule}"));
}

/// No rule gives that role, so a person did.
/// Somebody is back on the provider's list, and it has not said yet which groups they are in. What those of before gave stays
/// as it was, and they give nothing that is new. Those that were named since count as ever.
#[test]
fn a_group_that_is_only_known_from_before_keeps_and_gives_nothing() {
    for (stands, rules, expected) in [
        (
            "member cooks:member:follow",
            "cooks:member:follow",
            "nothing",
        ),
        (
            "member cooks:member:follow",
            "cooks:admin:follow",
            "nothing",
        ),
        ("stranger", "cooks:member:follow", "nothing"),
        (
            "stranger",
            "cooks:member:follow bakers:guest:follow",
            "join bakers:guest:follow",
        ),
        (
            "member cooks:member:follow",
            "bakers:admin:follow cooks:member:follow",
            "give bakers:admin:follow cooks:member:follow as admin",
        ),
    ] {
        let rules: Vec<GroupRule> = rules.split_whitespace().map(rule).collect();
        let rules: Vec<&GroupRule> = rules.iter().collect();
        let names = ["cooks", "bakers"].map(str::to_owned);
        let groups = KnownGroups::stored(&names, &names[..1]);
        let done = told(&decide(&standing(stands), &rules, Some(groups)));
        assert_eq!(done, expected, "{stands}, {rules:?}");
    }
}

#[test]
fn no_rule_touches_an_owner() {
    let stands = "owner family:admin:follow";
    for groups in [&["others"][..], &["family"], &[]] {
        assert_eq!(step(stands, "family:admin:follow", groups), "nothing");
    }
}

#[test]
fn what_a_rule_gave_that_is_gone_stays_until_another_one_is_followed() {
    check(&[
        ("member old:member:follow", "", &["others"], "nothing"),
        (
            "member old:member:follow",
            "new:guest:follow",
            &["others"],
            "nothing",
        ),
        // The group has a new name.
        (
            "member old:member:follow",
            "new:guest:follow",
            &["new"],
            "give new:guest:follow as guest",
        ),
        // They stepped down before the rule was deleted.
        (
            "member old:admin:follow",
            "new:guest:follow *:guest",
            &["others"],
            "nothing",
        ),
        // One that took nothing back when it was there stays what it is.
        (
            "member old:member",
            "new:guest:follow",
            &["new"],
            "give new:guest:follow old:member",
        ),
    ]);
}

/// The settings say something else about the same group since.
#[test]
fn a_rule_that_changes_its_kind_decides_about_what_it_gave() {
    check(&[
        (
            "member family:member",
            "family:member:follow",
            &["others"],
            "take out family:member",
        ),
        (
            "member family:member:follow",
            "family:guest",
            &["others"],
            "give family:member",
        ),
    ]);
}

#[test]
fn a_group_is_filled_by_every_rule_that_names_it() {
    let rules = ["parents", "kids"].map(|group| GroupFill {
        group: group.to_owned(),
        workspace: "home".to_owned().try_into().unwrap(),
        fills: "Family".to_owned().try_into().unwrap(),
    });
    let rules: Vec<&GroupFill> = rules.iter().collect();
    let by_rule = |group: &str| Seat::ByRule(group.to_owned());
    let (enters, leaves) = (
        |group: &str| Shift::In(group.to_owned()),
        |group: &str| Shift::Out(group.to_owned()),
    );
    for (seat, groups, expected) in [
        (Seat::Free, &["others"][..], Shift::Nothing),
        (Seat::Free, &["Parents", "kids "], Shift::Nothing),
        (Seat::Free, &["kids"], enters("kids")),
        (Seat::Free, &["kids", "parents"], enters("parents")),
        (Seat::Free, &[], Shift::Nothing),
        (by_rule("parents"), &["parents"], Shift::Nothing),
        // They are in it by another rule now.
        (by_rule("parents"), &["kids"], Shift::Nothing),
        (by_rule("parents"), &["others"], leaves("parents")),
        (by_rule("parents"), &["Parents"], leaves("parents")),
        // Its rule is gone. The others still decide about the group.
        (by_rule("old"), &["others"], leaves("old")),
        (by_rule("parents"), &[], Shift::Nothing),
        (by_rule("parents"), &[""], Shift::Nothing),
        (Seat::ByHand, &["others"], Shift::Nothing),
        (Seat::ByHand, &["parents"], Shift::Nothing),
    ] {
        let named: Vec<String> = groups.iter().map(|&group| group.to_owned()).collect();
        let done = shift(&seat, &rules, KnownGroups::new(&named));
        assert_eq!(done, expected, "{seat:?} in {groups:?}");
    }
}
