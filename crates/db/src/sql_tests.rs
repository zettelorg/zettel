use anyhow::Result;
use proptest::prelude::*;
use sqlx::Row as _;
use zettel_test_support::fixtures::PageWorld;

use super::*;
use crate::access::{as_reader, readable_cte};
use crate::write::tests::{scope, world};

fn text(writer: &SqlWriter) -> &str {
    &writer.text
}

#[test]
fn values_are_numbered_after_those_of_the_beginning() {
    let start = sqlx::query("SELECT $1, $2, $3 WHERE")
        .bind(1)
        .bind(2)
        .bind(3);
    let mut writer = SqlWriter::new(start);
    writer.push(" a = ").bind(4).push(" AND b = ").bind("five");
    assert_eq!(text(&writer), "SELECT $1, $2, $3 WHERE a = $4 AND b = $5");
    assert_eq!(writer.values.unwrap().len(), 5);

    let mut writer = SqlWriter::new("SELECT ");
    writer.bind(1);
    assert_eq!(text(&writer), "SELECT $1");
}

#[tokio::test]
async fn a_statement_goes_on_from_what_a_reader_can_see() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let mut writer = SqlWriter::new(as_reader::<()>(
        concat!(
            readable_cte!(),
            "SELECT p.title FROM pages p JOIN readable r ON r.id = p.access_list_id WHERE p.id IN ("
        ),
        &member,
    ));
    let asked = [pages.root, pages.orphaned, pages.diary];
    for (n, page) in asked.into_iter().enumerate() {
        writer.push(if n == 0 { "" } else { ", " }).bind(page.0);
    }
    writer.push(") ORDER BY p.title");
    let rows = writer.into_query()?.fetch_all(&db.pool).await?;
    let titles: Vec<String> = rows.iter().map(|row| row.get(0)).collect();
    assert_eq!(titles, ["Diary", "Plan"]);
    test_db.close().await
}

#[tokio::test]
async fn a_value_arrives_unchanged_whatever_is_in_it() -> Result<()> {
    let (test_db, _, db) = world().await?;
    for value in ["it's $9; -- \"x\" \\ $1", "'); DROP TABLE pages; --", ""] {
        let mut writer = SqlWriter::new("SELECT ");
        writer.bind(value).push("::text, ").bind(7).push("::int");
        let row = writer.into_query()?.fetch_one(&db.pool).await?;
        assert_eq!((row.get(0), row.get(1)), (value.to_owned(), 7));
    }
    test_db.close().await
}

/// What sqlx says about a value that Postgres could not take.
#[test]
fn a_value_that_cannot_be_encoded_fails_at_the_end() {
    struct Bad;
    impl Type<Postgres> for Bad {
        fn type_info() -> sqlx::postgres::PgTypeInfo {
            <i32 as Type<Postgres>>::type_info()
        }
    }
    impl Encode<'_, Postgres> for Bad {
        fn encode_by_ref(
            &self,
            _: &mut sqlx::postgres::PgArgumentBuffer,
        ) -> Result<sqlx::encode::IsNull, sqlx::error::BoxDynError> {
            Err("no".into())
        }
    }
    let mut writer = SqlWriter::new("SELECT ");
    writer.bind(Bad).push(", ").bind(1);
    assert!(matches!(writer.into_query(), Err(DbError::Internal(_))));
}

#[derive(Debug, Clone)]
enum Step {
    Push(&'static str),
    Bind(String),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        prop::sample::select(vec![" AND ", "(", ")", " a = ", ""]).prop_map(Step::Push),
        ".*".prop_map(Step::Bind),
        "[$0-9' ;-]{0,8}".prop_map(Step::Bind),
    ]
}

proptest! {
    #[test]
    fn the_text_is_made_of_literals_and_numbers_only(steps in prop::collection::vec(step(), 0..40)) {
        let mut writer = SqlWriter::new("SELECT 1 WHERE");
        let (mut expected, mut count) = ("SELECT 1 WHERE".to_owned(), 0);
        for step in steps {
            match step {
                Step::Push(sql) => {
                    writer.push(sql);
                    expected += sql;
                }
                Step::Bind(value) => {
                    writer.bind(value);
                    count += 1;
                    expected += &format!("${count}");
                }
            }
        }
        prop_assert_eq!(text(&writer), expected);
        prop_assert_eq!(writer.values.map(|values| values.len()).ok(), Some(count));
    }
}
