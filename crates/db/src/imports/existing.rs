//! Which notes of an import have a page already, from an earlier one.
//!
//! Every program gives a note an id that no other has, and by that it is found. **A note in a folder of Markdown has none**: it
//! is known by its path, and two folders that have nothing to do with each other can both have a `README.md` and a note for
//! each day. So a path only counts between two imports of one folder. Whether they are of one, the server guesses and a person
//! decides ([`EarlierFolder`]): whatever goes on with an earlier import puts new notes below pages that are there, and
//! whoever can open those can open them.

use std::collections::HashMap;

use sqlx::{FromRow, PgConnection};
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, EarlierFolder, EarlierFolderChoice, ImportId, ImportNeeds, PageId, UnlinkedChoice,
    UserId, WorkspaceId,
};

use super::list::import_room;
use crate::access::{as_person, as_reader, readable_cte};
use crate::codec::decode;
use crate::write::WorkspaceTx;
use crate::{DbError, Refusal};

/// `opened`: what earlier imports have of the pending notes of `$5`, whoever made them, with the page if it is there and can be
/// opened by the caller. `found`: for each note the newest of these pages. Of a folder that is one from an import in
/// `same_folder`, which `$same` says: without it no folder is asked about.
///
/// A page that they cannot open is as good as none, and nothing here says that it is there: what somebody else has imported
/// counts only as far as they can open it. Trilium has a few ids that are the same in each instance, such as `root`. Two
/// people who both import theirs would find each other's by those, so such an id only counts between two imports that have
/// another note in common.
///
/// The notes were stored a moment ago, so Postgres does not know yet how many there are. The `OFFSET 0` keeps it
/// from comparing all of them with all others: each is looked up by its id.
macro_rules! existing_cte {
    () => {
        $crate::imports::existing::existing_cte!("same_folder AS (SELECT NULL::uuid AS import_id WHERE FALSE)")
    };
    ($same:expr) => {
        concat!(
            readable_cte!(),
            ", known AS MATERIALIZED (
       SELECT n.ordinal, n.source_id ~ '^/' AS is_path, n.source_id ~ '^(root$|_)' AS is_in_all,
              n.source_sum & 4294967295 > 0 AS says_something, n.source_sum = old.source_sum AS is_same,
              old.import_id, old.page_id, old.state,
              old.state = 'imported' OR old.state = 'existing' AND NOT old.is_hopeless
                OR old.state IN ('existing', 'failed') AND n.is_hopeless AS has_page,
              n.source_sum IS NOT DISTINCT FROM old.source_sum AS is_unchanged, n.files_charge, n.unlinked_charge
         FROM import_items n
        CROSS JOIN LATERAL (
          SELECT o.workspace_id, o.import_id, o.page_id, o.state, o.source_sum, o.is_hopeless FROM import_items o
           WHERE o.source_id = n.source_id AND o.state <> 'skipped' AND o.state <> 'clone' OFFSET 0) old
        WHERE n.workspace_id = $1 AND n.import_id = $5 AND n.state = 'pending' AND n.source_id <> '/'
          AND old.workspace_id = $1 AND old.import_id <> $5
     ), opened AS MATERIALIZED (
       SELECT k.*, CASE WHEN k.has_page AND p.access_list_id IN (SELECT id FROM readable) THEN p.id END AS open_page
         FROM known k LEFT JOIN LATERAL (
              SELECT p.id, p.access_list_id FROM pages p
               WHERE p.workspace_id = $1 AND p.id = k.page_id AND p.trashed_at IS NULL OFFSET 0) p ON TRUE
     ), ",
            $same,
            ", alike AS (
       SELECT import_id FROM same_folder
       UNION ALL
       SELECT import_id FROM known WHERE NOT is_path GROUP BY import_id HAVING bool_or(NOT is_in_all)
     ), found AS (
       SELECT DISTINCT ON (ordinal) ordinal, open_page AS page_id, files_charge, unlinked_charge FROM opened
        WHERE open_page IS NOT NULL AND import_id IN (SELECT import_id FROM alike)
        ORDER BY ordinal, import_id DESC
     )"
        )
    };
}

pub(super) use existing_cte;

/// The imports of the same folder that this one goes on with: [`goes_on`] has found them.
macro_rules! given {
    () => {
        "same_folder AS (SELECT unnest($6::uuid[]) AS import_id)"
    };
}

/// `folders`: the earlier imports that can be of the same folder, because half of the smaller one of the two has the same paths,
/// counting the notes that say something. It `is_same` if at least three of them and half of the smaller folder say the same as
/// well, or if all of it is as it was, however little that is: whoever has nothing in common but a template for each day has two folders. `nearest`: the one to ask about.
macro_rules! folders {
    () => {
        "agreeing AS (
       SELECT o.import_id, count(*) FILTER (WHERE o.is_same AND o.says_something) AS equal,
              count(*) FILTER (WHERE o.says_something) AS shared, count(*) FILTER (WHERE o.is_unchanged) AS unchanged
         FROM opened o JOIN imports i ON i.workspace_id = $1 AND i.id = o.import_id
        WHERE o.is_path AND (i.created_by = $2 OR o.open_page IS NOT NULL)
        GROUP BY o.import_id HAVING bool_or(o.open_page IS NOT NULL)
     ), folders AS (
       SELECT a.import_id, a.equal, is_whole OR a.equal >= 3 AND 2 * a.equal >= smaller AS is_same
         FROM agreeing a CROSS JOIN LATERAL (
              SELECT count(*) FILTER (WHERE o.source_sum & 4294967295 > 0) AS notes, count(*) AS entries FROM import_items o
               WHERE o.workspace_id = $1 AND o.import_id = a.import_id AND o.source_id <> '/' AND o.state <> 'skipped') theirs
        CROSS JOIN (SELECT count(*) FILTER (WHERE n.source_sum & 4294967295 > 0) AS notes, count(*) AS entries FROM import_items n
                     WHERE n.workspace_id = $1 AND n.import_id = $5 AND n.source_id <> '/' AND n.state <> 'skipped') ours
        CROSS JOIN LATERAL (SELECT least(ours.notes, theirs.notes) AS smaller,
                                   a.unchanged = ours.entries AND a.unchanged = theirs.entries AS is_whole) judged
        WHERE is_whole OR a.shared > 0 AND 2 * a.shared >= smaller
     ), nearest AS (
       SELECT * FROM folders ORDER BY is_same DESC, equal DESC, import_id DESC LIMIT 1
     ), same_folder AS (
       SELECT import_id FROM folders WHERE is_same OR import_id = (SELECT import_id FROM nearest))"
    };
}

/// `news`: the files of the folder that no page has yet and none will have by itself, each with its size: they belong to notes
/// that have a page, or only such a note shows them. Those pages stay as they are, so the files go on a page of their own. A file of another size is another one.
///
/// What an earlier import was to leave out nobody has, and it comes along now if somebody wants it.
macro_rules! new_files_cte {
    ($same:expr) => {
        concat!(
            existing_cte!($same),
            ", told AS (
       SELECT ordinal, bool_or(is_there) AS is_there
         FROM (SELECT ordinal, TRUE AS is_there FROM found
               UNION ALL
               SELECT n.ordinal, FALSE FROM import_items n
                WHERE n.workspace_id = $1 AND n.import_id = $5 AND n.state = 'pending'
                  AND (n.attachments <> '[]' OR n.shows <> '{}')) each
        WHERE EXISTS (SELECT 1 FROM same_folder) GROUP BY ordinal
     ), ours AS (
       SELECT t.is_there OR n.source_id = '/' AS is_there, n.attachments, n.unlinked || n.shows AS wanted
         FROM told t CROSS JOIN LATERAL (
              SELECT n.source_id, n.attachments, n.unlinked, n.shows FROM import_items n
               WHERE n.workspace_id = $1 AND n.import_id = $5 AND n.ordinal = t.ordinal OFFSET 0) n
     ), files AS (
       SELECT own ->> 0 AS id, (own ->> 1)::bigint AS size, 'here' AS found_as
         FROM ours CROSS JOIN LATERAL jsonb_array_elements(ours.attachments) AS own
       UNION ALL
       SELECT unnest(ours.wanted), NULL, CASE WHEN ours.is_there THEN 'loose' ELSE 'shown' END FROM ours
       UNION ALL
       SELECT unnest(o.shows), NULL, 'shown'
         FROM same_folder s CROSS JOIN LATERAL (
              SELECT o.shows FROM import_items o WHERE o.workspace_id = $1 AND o.import_id = s.import_id
                 AND o.state IN ('imported', 'failed') OFFSET 0) o
       UNION ALL
       SELECT own ->> 0, (own ->> 1)::bigint, 'kept'
         FROM same_folder s JOIN imports i ON i.workspace_id = $1 AND i.id = s.import_id
                                          AND i.choices ->> 'unlinked_attachments' = 'append'
        CROSS JOIN LATERAL (
              SELECT o.attachments FROM import_items o WHERE o.workspace_id = $1 AND o.import_id = i.id
                 AND o.state IN ('imported', 'failed') OFFSET 0) o
        CROSS JOIN LATERAL jsonb_array_elements(o.attachments) AS own
     ), news AS (
       SELECT id, max(size) FILTER (WHERE found_as = 'here') AS size FROM files GROUP BY id
       HAVING bool_or(found_as = 'here') AND bool_or(found_as = 'loose') AND NOT bool_or(found_as = 'shown')
          AND NOT coalesce(max(size) FILTER (WHERE found_as = 'here') = ANY(array_agg(size) FILTER (WHERE found_as = 'kept')), FALSE)
     )"
        )
    };
}

const MARK_EXISTING: &str = concat!(
    existing_cte!(given!()),
    " UPDATE import_items n SET state = 'existing', page_id = found.page_id, files_charge = 0, unlinked_charge = 0,
            warnings = '[]', details = '[]'
        FROM found WHERE n.workspace_id = $1 AND n.import_id = $5 AND n.ordinal = found.ordinal
      RETURNING n.ordinal"
);

/// Gives the notes that get a page now the ids that these were to have in an import that did not come to its end. The
/// pages which that has made name them already. It is one of the caller, or one that has made pages which they can open:
/// of any other they must not find out that it was there.
const TAKE_OVER_IDS: &str = concat!(
    existing_cte!(given!()),
    ", made AS (SELECT DISTINCT import_id FROM opened WHERE open_page IS NOT NULL
     ), promised AS (
       SELECT DISTINCT ON (k.ordinal) k.ordinal, k.page_id
         FROM known k JOIN imports i ON i.workspace_id = $1 AND i.id = k.import_id
        WHERE k.state = 'pending' AND i.status IN ('failed', 'cancelled')
          AND (i.created_by = $2 OR k.import_id IN (SELECT import_id FROM made))
          AND (NOT k.is_path AND NOT k.is_in_all OR k.import_id IN (SELECT import_id FROM alike))
          AND NOT EXISTS (SELECT 1 FROM pages p WHERE p.workspace_id = $1 AND p.id = k.page_id)
        ORDER BY k.ordinal, k.import_id IN (SELECT import_id FROM made) DESC, k.import_id DESC
     ) UPDATE import_items n SET page_id = promised.page_id
         FROM promised WHERE n.workspace_id = $1 AND n.import_id = $5 AND n.ordinal = promised.ordinal
       RETURNING n.ordinal"
);

/// The page of the loose files gets those that are new. It comes last, and is not in the list yet if every file is in a folder
/// with a page.
const KEEP_NEW_FILES: &str = concat!(
    new_files_cte!(given!()),
    " INSERT INTO import_items (workspace_id, import_id, ordinal, source_id, title, note_type, state, page_id, is_read,
                                attachments, unlinked, unlinked_charge)
      SELECT $1, $5, (SELECT count(*) FROM import_items WHERE workspace_id = $1 AND import_id = $5 AND source_id <> '/'),
             '/', 'Files', 'files', 'pending', uuidv7(), TRUE,
             jsonb_agg(jsonb_build_array(id, size) ORDER BY id), array_agg(id ORDER BY id), sum(storage_charge(size))
        FROM news HAVING count(*) > 0
      ON CONFLICT (workspace_id, import_id, ordinal) DO UPDATE
         SET attachments = excluded.attachments, unlinked = excluded.unlinked, unlinked_charge = excluded.unlinked_charge
      RETURNING ordinal"
);

/// If there are no new ones, that page is there already, as it is for a note.
const MARK_FILES: &str = concat!(
    existing_cte!(given!()),
    " UPDATE import_items n SET state = 'existing', page_id = there.page_id, unlinked_charge = 0, warnings = '[]'
        FROM (SELECT p.id AS page_id FROM import_items o
                JOIN pages p ON p.workspace_id = $1 AND p.id = o.page_id AND p.trashed_at IS NULL
               WHERE o.workspace_id = $1 AND o.import_id IN (SELECT import_id FROM same_folder) AND o.source_id = '/'
                 AND o.state IN ('imported', 'existing') AND p.access_list_id IN (SELECT id FROM readable)
               ORDER BY o.import_id DESC LIMIT 1) there
       WHERE n.workspace_id = $1 AND n.import_id = $5 AND n.source_id = '/' RETURNING n.ordinal"
);

const COUNT_EXISTING: &str = concat!(
    new_files_cte!(folders!()),
    ", marked AS (
       SELECT count(*) AS notes, coalesce(sum(files_charge), 0)::bigint AS files_charge,
              coalesce(sum(unlinked_charge), 0)::bigint AS unlinked_charge FROM found
     ), loose AS (
       SELECT count(*) AS notes, coalesce(sum(n.unlinked_charge), 0)::bigint AS charge FROM import_items n
        WHERE n.workspace_id = $1 AND n.import_id = $5 AND n.source_id = '/'
     ), new_files AS (SELECT count(*) AS files, coalesce(sum(storage_charge(size)), 0)::bigint AS charge FROM news)
     SELECT marked.files_charge, new_files.files AS new_files, ARRAY(SELECT import_id FROM same_folder) AS same_folder,
            CASE WHEN nearest.import_id IS NULL OR new_files.files > 0 THEN marked.notes
                 ELSE marked.notes + loose.notes END AS notes, nearest.import_id AS earlier, i.created_at AS earlier_at, nearest.is_same,
            CASE WHEN nearest.import_id IS NULL THEN marked.unlinked_charge
                 ELSE marked.unlinked_charge + loose.charge - new_files.charge END AS unlinked_charge
       FROM marked CROSS JOIN loose CROSS JOIN new_files LEFT JOIN nearest ON TRUE
       LEFT JOIN imports i ON i.workspace_id = $1 AND i.id = nearest.import_id"
);

/// The notes of an import that have a page already, and what their files would count for the workspace. If there is an earlier
/// import of what can be the same folder, that is how it is for whoever goes on with that.
#[derive(Debug, Default, FromRow)]
pub(super) struct Existing {
    notes: i64,
    new_files: i64,
    files_charge: i64,
    unlinked_charge: i64,
    earlier: Option<Uuid>,
    earlier_at: Option<OffsetDateTime>,
    is_same: Option<bool>,
    same_folder: Vec<Uuid>,
}

/// What all files of an import count, and how much room there is.
#[derive(Debug, Clone, Copy)]
pub(super) struct Charges {
    pub(super) files: i64,
    pub(super) unlinked: i64,
    pub(super) free: i64,
}

impl Existing {
    fn proposal(&self) -> Option<EarlierFolderChoice> {
        self.is_same.map(|is_same| match is_same {
            true => EarlierFolderChoice::GoOn,
            false => EarlierFolderChoice::AsNew,
        })
    }

    /// What the import finds and takes if nobody says anything else, and what there is to decide.
    pub(super) fn needs(
        &self,
        all: Charges,
    ) -> Result<(ImportNeeds, Option<EarlierFolder>), DbError> {
        let found = ImportNeeds {
            existing: decode(self.notes)?,
            new_files: decode(self.new_files)?,
            room: import_room(
                all.files - self.files_charge,
                all.unlinked - self.unlinked_charge,
                all.free,
            )?,
        };
        let earlier = self.earlier.zip(self.earlier_at).zip(self.proposal());
        let Some(((import, at), proposal)) = earlier else {
            return Ok((found, None));
        };
        let as_new = ImportNeeds {
            existing: 0,
            new_files: 0,
            room: import_room(all.files, all.unlinked, all.free)?,
        };
        let proposed = match proposal {
            EarlierFolderChoice::GoOn => found,
            EarlierFolderChoice::AsNew => as_new,
        };
        let earlier = EarlierFolder {
            import_id: ImportId(import),
            at: at.into(),
            proposal,
            go_on: found,
            as_new,
        };
        Ok((proposed, Some(earlier)))
    }
}

/// What would be marked if `creator` started the import now.
pub(super) async fn existing(
    conn: &mut PgConnection,
    (workspace, import): (WorkspaceId, ImportId),
    creator: UserId,
) -> Result<Existing, DbError> {
    let counted = as_person::<Existing>(COUNT_EXISTING, workspace, creator, AccessLevel::Full);
    Ok(counted.bind(import.0).fetch_one(conn).await?)
}

/// The earlier imports of the same folder that this one goes on with: none for a new one, and for one that is of no folder.
#[derive(Debug)]
pub(super) struct GoesOn {
    is_folder: bool,
    with: Vec<Uuid>,
}

/// What an import goes on with, as somebody says it, or as the server proposes it.
pub(super) async fn goes_on(
    tx: &mut WorkspaceTx,
    import: ImportId,
    (is_folder, said): (bool, Option<EarlierFolderChoice>),
) -> Result<GoesOn, DbError> {
    match (is_folder, said) {
        (false, None) | (true, Some(EarlierFolderChoice::AsNew)) => {
            return Ok(GoesOn {
                is_folder,
                with: Vec::new(),
            });
        }
        (false, Some(_)) => return Err(Refusal::NO_FOLDER.into()),
        (true, None | Some(EarlierFolderChoice::GoOn)) => {}
    }
    let counted = as_reader::<Existing>(COUNT_EXISTING, tx.scope()).bind(import.0);
    let found = counted.fetch_one(tx.conn()).await?;
    let proposal = found.proposal();
    if said.is_some() && proposal.is_none() {
        return Err(Refusal::NO_EARLIER_FOLDER.into());
    }
    let with = match said.or(proposal) {
        Some(EarlierFolderChoice::GoOn) => found.same_folder,
        Some(EarlierFolderChoice::AsNew) | None => Vec::new(),
    };
    Ok(GoesOn { is_folder, with })
}

/// Marks as `existing` every note whose page is there, and fails if a public link would show what is put below one of those
/// and nobody has agreed to it. Returns the public ones that somebody has agreed to.
pub(super) async fn mark_existing(
    tx: &mut WorkspaceTx,
    import: ImportId,
    (goes_on, unlinked): (&GoesOn, UnlinkedChoice),
) -> Result<Vec<PageId>, DbError> {
    // First the ids: which import they come from is seen by the pages that it has made of the other notes.
    let taken_over = as_reader::<(i32,)>(TAKE_OVER_IDS, tx.scope()).bind(import.0);
    taken_over.bind(&goes_on.with).fetch_all(tx.conn()).await?;
    if goes_on.is_folder {
        keep_loose_files(tx, import, (goes_on, unlinked)).await?;
    }
    let marked = as_reader::<(i32,)>(MARK_EXISTING, tx.scope()).bind(import.0);
    marked.bind(&goes_on.with).fetch_all(tx.conn()).await?;
    agree_to_fill(tx, import).await
}

/// Asks about each page that is there and gets something of this import below it. That is the nearest one above a note in which
/// whoever imports it may write: see `insert_imported`. Returns those that a public link shows, which somebody has agreed to.
async fn agree_to_fill(tx: &mut WorkspaceTx, import: ImportId) -> Result<Vec<PageId>, DbError> {
    let above: Vec<(i32, Option<i32>, Uuid, bool)> = sqlx::query_as(
        "WITH RECURSIVE above AS (
           SELECT DISTINCT parent_ordinal AS ordinal, TRUE AS is_first FROM import_items
            WHERE workspace_id = $1 AND import_id = $2 AND state = 'pending' AND parent_ordinal IS NOT NULL
              AND EXISTS (SELECT 1 FROM public_links WHERE workspace_id = $1)
           UNION
           SELECT n.parent_ordinal, FALSE FROM above CROSS JOIN LATERAL (
                  SELECT a.parent_ordinal FROM import_items a
                   WHERE a.workspace_id = $1 AND a.import_id = $2 AND a.ordinal = above.ordinal
                     AND a.state = 'existing' AND a.parent_ordinal IS NOT NULL OFFSET 0) n
         ) SELECT n.ordinal, n.parent_ordinal, n.page_id, bool_or(above.is_first)
             FROM above JOIN import_items n ON n.workspace_id = $1 AND n.import_id = $2 AND n.ordinal = above.ordinal
            WHERE n.state = 'existing' GROUP BY n.ordinal, n.parent_ordinal, n.page_id",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(import.0)
    .fetch_all(tx.conn())
    .await?;
    let firsts = above.iter().filter(|(.., is_first)| *is_first);
    let mut open: Vec<i32> = firsts.map(|(ordinal, ..)| *ordinal).collect();
    let mut above: HashMap<i32, (Option<i32>, PageId)> = above
        .into_iter()
        .map(|(ordinal, parent, page, _)| (ordinal, (parent, PageId(page))))
        .collect();
    let mut filled = Vec::new();
    while let Some(ordinal) = open.pop() {
        // Each once: what is above it is the same for all.
        let Some((parent, page)) = above.remove(&ordinal) else {
            continue;
        };
        match tx.live_page(page, AccessLevel::Edit).await {
            Ok(page) => filled.push((page.page_id(), page.level())),
            Err(DbError::Refused(_)) => open.extend(parent),
            Err(error) => return Err(error),
        }
    }
    tx.agree_to_fill(&filled).await
}

/// Sees to the page of the files that no note shows: it has the new ones, or is there already, or is left out, because it would
/// be empty.
async fn keep_loose_files(
    tx: &mut WorkspaceTx,
    import: ImportId,
    choices: (&GoesOn, UnlinkedChoice),
) -> Result<(), DbError> {
    let before = pages_of_files(tx, import).await?;
    settle_page_of_files(tx, import, choices).await?;
    let more = pages_of_files(tx, import).await? - before;
    if more == 0 {
        return Ok(());
    }
    // Every note that the report counts comes to something, and nothing else does.
    sqlx::query(
        "UPDATE imports SET report = report || jsonb_build_object(
                  'notes_in_export', (report ->> 'notes_in_export')::bigint + $3,
                  'importable', (report ->> 'importable')::bigint + $3)
          WHERE workspace_id = $1 AND id = $2",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(import.0)
    .bind(more)
    .execute(tx.conn())
    .await?;
    Ok(())
}

async fn pages_of_files(tx: &mut WorkspaceTx, import: ImportId) -> Result<i64, DbError> {
    let count = sqlx::query_scalar(
        "SELECT count(*) FROM import_items WHERE workspace_id = $1 AND import_id = $2 AND source_id = '/'",
    );
    let count = count.bind(tx.scope().workspace_id().0).bind(import.0);
    Ok(count.fetch_one(tx.conn()).await?)
}

async fn settle_page_of_files(
    tx: &mut WorkspaceTx,
    import: ImportId,
    (goes_on, unlinked): (&GoesOn, UnlinkedChoice),
) -> Result<(), DbError> {
    if unlinked == UnlinkedChoice::Append && goes_on.with.is_empty() {
        // A note can show one of them in a way that only its text says.
        return drop_page_of_files(tx, import, true).await;
    }
    if unlinked == UnlinkedChoice::Append {
        for statement in [KEEP_NEW_FILES, MARK_FILES] {
            let done = as_reader::<(i32,)>(statement, tx.scope()).bind(import.0);
            if done
                .bind(&goes_on.with)
                .fetch_optional(tx.conn())
                .await?
                .is_some()
            {
                return Ok(());
            }
        }
    }
    drop_page_of_files(tx, import, false).await
}

async fn drop_page_of_files(
    tx: &mut WorkspaceTx,
    import: ImportId,
    only_if_empty: bool,
) -> Result<(), DbError> {
    sqlx::query(
        "DELETE FROM import_items WHERE workspace_id = $1 AND import_id = $2 AND source_id = '/'
            AND (unlinked = '{}' OR NOT $3)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(import.0)
    .bind(only_if_empty)
    .execute(tx.conn())
    .await?;
    Ok(())
}
