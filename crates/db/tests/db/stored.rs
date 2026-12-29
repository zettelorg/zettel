//! The limits of text and the words of enums are written twice: in Rust, where a request is
//! refused with a clear message, and in SQL, where a bug is stopped. These tests hold the two
//! together.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result, bail};
use sqlx::PgPool;
use zettel_api::{
    AccessLevel, AiConversationTitle, AiQuestion, AiTurnFailure, AiTurnStanding, AiTurnState,
    BlockColor, CommentQuote, DisplayName, EmailAddress, FileName, GroupName, GuestLevel, Icon,
    ImportItemFilter, InstanceRole, InviteLabel, InviteRole, Made, PageTitle, Position, ReturnPath,
    SearchText, SpaceName, TagName, ThreadAnchor, ThreadState, TokenName, TokenScope, TokenVia,
    VersionName, WorkspaceName, WorkspaceRole, WorkspaceSlug,
};
use zettel_db::assistant::Lookup;
use zettel_test_support::fixtures::{
    AssistantWorld, BodyWorld, Comments, Imports, PageWorld, Tags, words as said,
};

use crate::support::world;

/// A column that holds text of one type: how to write it, the longest value, and one more
/// character. Every statement changes all rows of the column's table, so there are always some.
struct Column {
    write: &'static str,
    longest: String,
    too_long: String,
}

/// `T` accepts `longest` and refuses `too_long`.
fn column<T>(write: &'static str, longest: String) -> Result<Column>
where
    T: TryFrom<String> + Into<String>,
    T::Error: std::fmt::Debug,
{
    let too_long = format!("a{longest}");
    if T::try_from(too_long.clone()).is_ok() {
        bail!("{write}: the longest value is longer");
    }
    match T::try_from(longest) {
        Ok(longest) => Ok(Column {
            write,
            longest: longest.into(),
            too_long,
        }),
        Err(error) => bail!("{write}: {error:?}"),
    }
}

async fn write(pool: &PgPool, sql: &'static str, value: &str) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(sql).bind(value).execute(pool).await?;
    Ok(done.rows_affected())
}

#[tokio::test]
async fn columns_hold_the_longest_text_and_no_more() -> Result<()> {
    let (db, world, _) = world().await?;
    let pool = db.pool();
    // Unique columns: leave one row to write.
    for sql in [
        "DELETE FROM workspaces WHERE slug = 'b'",
        "DELETE FROM users WHERE email NOT LIKE 'root@%' AND id NOT IN (SELECT user_id FROM memberships)",
    ] {
        sqlx::query(sql).execute(pool).await?;
    }
    sqlx::query(
        "INSERT INTO sso_attempts (state_sha256, issuer, purpose, return_to, expires_at)
         VALUES (sha256('state'), 'issuer', 'sign_in', '/', now())",
    )
    .execute(pool)
    .await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    BodyWorld::create(&db, &world.a, &pages).await?;
    let tags = Tags::new(&db, &world.a).await?;
    tags.tag("Soup", BlockColor::Blue, &[]).await?;
    let imports = Imports::new(&db, &world.a);
    imports.ready(&world.a.member, "notes.zip").await?;
    AssistantWorld::create(&db, &world.a).await?;
    AssistantWorld::talk(&db, &world.a, &world.a.member, pages.child).await?;
    let comments = Comments::new(&db, &world.a);
    let line = said("About these words.");
    comments.thread(pages.root, &world.a.owner, &line).await?;
    let email = format!("{}@example.org", "a".repeat(EmailAddress::MAX_CHARS - 12));
    // Characters, not bytes, on both sides.
    let wide = |chars| "é".repeat(chars);
    let columns = [
        column::<DisplayName>(
            "UPDATE users SET display_name = $1",
            wide(DisplayName::MAX_CHARS),
        )?,
        column::<EmailAddress>(
            "UPDATE users SET email = $1 WHERE email LIKE 'root@%'",
            email,
        )?,
        column::<WorkspaceName>(
            "UPDATE workspaces SET name = $1",
            wide(WorkspaceName::MAX_CHARS),
        )?,
        column::<WorkspaceSlug>(
            "UPDATE workspaces SET slug = $1",
            "a".repeat(WorkspaceSlug::MAX_CHARS),
        )?,
        column::<GroupName>("UPDATE groups SET name = $1", wide(GroupName::MAX_CHARS))?,
        column::<TokenName>(
            "UPDATE api_tokens SET name = $1",
            wide(TokenName::MAX_CHARS),
        )?,
        column::<ReturnPath>(
            "UPDATE sso_attempts SET return_to = $1",
            format!("/w/{}", "a".repeat(ReturnPath::MAX_CHARS - 3)),
        )?,
        column::<InviteLabel>(
            "UPDATE invites SET label = $1",
            wide(InviteLabel::MAX_CHARS),
        )?,
        column::<SpaceName>("UPDATE spaces SET name = $1", wide(SpaceName::MAX_CHARS))?,
        column::<Icon>("UPDATE spaces SET icon = $1", wide(Icon::MAX_CHARS))?,
        column::<Position>(
            "UPDATE spaces SET position = $1 WHERE id = (SELECT id FROM spaces LIMIT 1)",
            "a".repeat(Position::MAX_CHARS),
        )?,
        column::<PageTitle>("UPDATE pages SET title = $1", wide(PageTitle::MAX_CHARS))?,
        column::<Icon>("UPDATE pages SET icon = $1", wide(Icon::MAX_CHARS))?,
        // Siblings differ in theirs.
        column::<Position>(
            "UPDATE pages SET position = $1 WHERE id = (SELECT id FROM pages LIMIT 1)",
            "a".repeat(Position::MAX_CHARS),
        )?,
        column::<VersionName>(
            "UPDATE page_revision SET name = $1",
            wide(VersionName::MAX_CHARS),
        )?,
        column::<TagName>(
            "UPDATE property_options SET name = $1",
            wide(TagName::MAX_CHARS),
        )?,
        column::<Position>(
            "UPDATE property_options SET position = $1",
            "a".repeat(Position::MAX_CHARS),
        )?,
        column::<FileName>(
            "UPDATE imports SET file_name = $1",
            wide(FileName::MAX_CHARS),
        )?,
        column::<AiConversationTitle>(
            "UPDATE ai_conversations SET title = $1",
            wide(AiConversationTitle::MAX_CHARS),
        )?,
        column::<AiQuestion>(
            "UPDATE ai_turns SET question = $1",
            wide(AiQuestion::MAX_CHARS),
        )?,
        // Only a search has words.
        column::<SearchText>(
            "UPDATE ai_lookups SET words = $1 WHERE kind = 'search'",
            wide(SearchText::MAX_CHARS),
        )?,
        // Only a thread about words has them.
        column::<CommentQuote>(
            "UPDATE comment_threads
                SET anchor = 'detached', marked_generation = 0, marked_seq = 0, quote = $1",
            wide(CommentQuote::MAX_CHARS),
        )?,
    ];
    for column in columns {
        let sql = column.write;
        let refused = write(pool, sql, &column.too_long).await;
        let refused = refused
            .err()
            .with_context(|| format!("{sql}: too long, but stored"))?;
        let refused = refused.as_database_error().and_then(|error| error.code());
        assert_eq!(
            refused.as_deref(),
            Some("23514"),
            "{sql}: not a check constraint"
        );
        assert!(write(pool, sql, &column.longest).await? > 0, "{sql}");
    }
    assert_eq!(world.a.slug, "a");
    db.close().await
}

/// `btrim` strips spaces only, and Rust every kind of white space. So SQL accepts some text that
/// Rust would have trimmed, but never refuses what Rust accepts.
#[tokio::test]
async fn trimmed_text_is_trimmed_enough_for_the_database() -> Result<()> {
    let (db, ..) = world().await?;
    let sql = "UPDATE users SET display_name = $1";
    for around in [" ", "\u{a0}", "\u{3000}", "\t \n"] {
        let name = DisplayName::try_from(format!("{around}Ana{around}"))?;
        assert_eq!(name.as_str(), "Ana");
        assert!(write(db.pool(), sql, name.as_str()).await? > 0);
    }
    assert!(write(db.pool(), sql, " Ana").await.is_err());
    db.close().await
}

/// The words in a check such as `role IN ('owner', 'admin')`.
async fn words(pool: &PgPool, constraint: &str) -> Result<BTreeSet<String>> {
    let definition: String = sqlx::query_scalar(
        "SELECT pg_get_constraintdef(oid) FROM pg_constraint WHERE conname = $1",
    )
    .bind(constraint)
    .fetch_one(pool)
    .await
    .with_context(|| constraint.to_owned())?;
    let quoted = definition.split('\'').skip(1).step_by(2);
    Ok(quoted.map(str::to_owned).collect())
}

fn known<T: Copy>(all: &[T], as_str: fn(T) -> &'static str) -> BTreeSet<String> {
    all.iter().map(|word| as_str(*word).to_owned()).collect()
}

/// In both directions: a word only Rust knows would be a 500, and one only SQL knows a row that
/// cannot be read.
#[tokio::test]
async fn enums_have_the_same_words_in_both_places() -> Result<()> {
    let (db, ..) = world().await?;
    for (constraint, known) in [
        (
            "users_instance_role_check",
            known(InstanceRole::ALL, InstanceRole::as_str),
        ),
        (
            "memberships_role_check",
            known(WorkspaceRole::ALL, WorkspaceRole::as_str),
        ),
        (
            "invites_role_check",
            known(InviteRole::ALL, InviteRole::as_str),
        ),
        (
            "api_tokens_scope_check",
            known(TokenScope::ALL, TokenScope::as_str),
        ),
        (
            "property_options_color_check",
            known(BlockColor::ALL, BlockColor::as_str),
        ),
        (
            "import_items_state_check",
            known(ImportItemFilter::ALL, ImportItemFilter::as_str),
        ),
        (
            "ai_turns_state_check",
            AiTurnState::WORDS.map(str::to_owned).into(),
        ),
        (
            "ai_turns_failure_check",
            known(AiTurnFailure::ALL, AiTurnFailure::as_str),
        ),
        (
            "ai_turns_standing_check",
            known(AiTurnStanding::ALL, AiTurnStanding::as_str),
        ),
        (
            "ai_lookups_kind_check",
            Lookup::KINDS.map(str::to_owned).into(),
        ),
        (
            "comment_threads_state_check",
            known(ThreadState::ALL, ThreadState::as_str),
        ),
        (
            "comment_threads_anchor_check",
            // And what a thread is while it is not there, which nobody is given.
            ThreadAnchor::KINDS
                .into_iter()
                .chain(["placing"])
                .map(str::to_owned)
                .collect(),
        ),
        ("comments_via_check", known(TokenVia::ALL, TokenVia::as_str)),
    ] {
        assert_eq!(words(db.pool(), constraint).await?, known, "{constraint}");
    }
    db.close().await
}

/// The numbers in a check such as `level IN (10, 20)`.
async fn numbers(pool: &PgPool, constraint: &str) -> Result<Vec<i16>> {
    let definition: String = sqlx::query_scalar(
        "SELECT pg_get_constraintdef(oid) FROM pg_constraint WHERE conname = $1",
    )
    .bind(constraint)
    .fetch_one(pool)
    .await
    .with_context(|| constraint.to_owned())?;
    let numbers = definition.split(|c: char| !c.is_ascii_digit());
    let numbers = numbers.filter(|digits| !digits.is_empty());
    Ok(numbers.map(str::parse).collect::<Result<_, _>>()?)
}

#[tokio::test]
async fn levels_have_the_same_numbers_in_both_places() -> Result<()> {
    let (db, ..) = world().await?;
    let levels = numbers(db.pool(), "access_grants_level_check").await?;
    assert_eq!(levels, AccessLevel::ALL.map(AccessLevel::as_i16));
    let guest = [GuestLevel::View, GuestLevel::Comment, GuestLevel::Edit];
    let levels = numbers(db.pool(), "invites_level_check").await?;
    assert_eq!(levels, guest.map(|level| AccessLevel::from(level).as_i16()));
    assert_eq!(
        words(db.pool(), "spaces_kind_check").await?,
        BTreeSet::from(["private".to_owned(), "team".to_owned()]),
        "read by `space_kind` in codec.rs"
    );
    let made = Made::KINDS.iter().map(|kind| (*kind).to_owned());
    assert_eq!(
        words(db.pool(), "done_changes_made_kind_check").await?,
        made.collect::<BTreeSet<_>>()
    );
    db.close().await
}
