use serde_json::{Value, json};

use super::*;

fn read(body: Value) -> Result<GrantWish, WrongField> {
    let said: SetAccess = serde_json::from_value(body).unwrap();
    GrantWish::try_from(said)
}

/// Every set of the five that say who, with every level.
#[test]
fn exactly_one_field_says_who_it_is_about() {
    let (user_id, group_id) = (UserId::generate(), GroupId::generate());
    let email = EmailAddress::try_from("ana@example.org".to_owned()).unwrap();
    let person = DisplayName::try_from("Ana".to_owned()).unwrap();
    let ways = [
        (
            "user_id",
            json!(user_id),
            Sharee::Known(Grantee::User { user_id }),
        ),
        (
            "group_id",
            json!(group_id),
            Sharee::Known(Grantee::Group { group_id }),
        ),
        ("email", json!("ana@example.org"), Sharee::Email(email)),
        ("person", json!("Ana"), Sharee::Person(person)),
        ("everyone", json!(true), Sharee::Known(Grantee::Everyone)),
    ];
    for chosen in 0..1_u32 << ways.len() {
        let is_chosen = |n: usize| chosen & (1 << n) != 0;
        let mut body = json!({ "level": "edit" });
        for (n, (field, value, _)) in ways.iter().enumerate() {
            // Many programs send what they leave out as `null`.
            body[field] = if is_chosen(n) {
                value.clone()
            } else {
                Value::Null
            };
        }
        let named: Vec<_> = (0..ways.len()).filter(|n| is_chosen(*n)).collect();
        let read = read(body.clone());
        match named.as_slice() {
            [] => assert_eq!(read.unwrap_err().field, "user_id", "{body}"),
            [only] => assert_eq!(read.unwrap().who, ways[*only].2, "{body}"),
            [_, second, ..] => assert_eq!(read.unwrap_err().field, ways[*second].0, "{body}"),
        }
    }
    let nobody = read(json!({ "everyone": false, "level": "view" }));
    assert_eq!(nobody.unwrap_err().field, "user_id");
}

#[test]
fn every_wish_is_read_as_it_is_written() {
    for level in ["none", "view", "comment", "edit", "full"] {
        let body = json!({ "everyone": true, "level": level });
        let wish = read(body.clone()).unwrap();
        assert_eq!(
            wish.change == GrantChange::Remove,
            level == "none",
            "{level}"
        );
        assert_eq!(serde_json::to_value(SetAccess::from(wish)).unwrap(), body);
    }
    // To take access away has to be said.
    for body in [
        json!({ "everyone": true }),
        json!({ "everyone": true, "level": null }),
    ] {
        assert!(serde_json::from_value::<SetAccess>(body).is_err());
    }
}

#[test]
fn a_level_that_is_none_is_the_lowest() {
    let levels = [None, Some(AccessLevel::View), Some(AccessLevel::Comment)]
        .into_iter()
        .chain([Some(AccessLevel::Edit), Some(AccessLevel::Full)]);
    let given: Vec<GivenLevel> = levels.map(GivenLevel::from).collect();
    assert!(given.is_sorted());
    assert_eq!(given.first(), Some(&GivenLevel::None));
}
