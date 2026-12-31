//! The keys that access rests on, word for word.

use anyhow::Result;
use zettel_test_support::TestDb;

/// The tables whose keys decide who can read a page or a file.
const ACCESS: [&str; 8] = [
    "access_grants",
    "access_lists",
    "files",
    "invites",
    "page_favorites",
    "page_visits",
    "pages",
    "spaces",
];

/// Their foreign keys and the triggers that Postgres runs at a commit, word for word. The names alone
/// do not say that a list is of the same space as the page, or that what somebody keeps goes away
/// when they leave.
const DEFINITIONS: &[(&str, &str)] = &[
    (
        "access_grants.access_grants_granted_by_fkey",
        "FOREIGN KEY (granted_by) REFERENCES users(id) ON DELETE SET NULL",
    ),
    (
        "access_grants.access_grants_group_fkey",
        "FOREIGN KEY (workspace_id, group_id) REFERENCES groups(workspace_id, id) ON DELETE CASCADE",
    ),
    (
        "access_grants.access_grants_list_fkey",
        "FOREIGN KEY (workspace_id, access_list_id) REFERENCES access_lists(workspace_id, id) ON DELETE CASCADE",
    ),
    (
        "access_grants.access_grants_member_fkey",
        "FOREIGN KEY (workspace_id, user_id) REFERENCES memberships(workspace_id, user_id) ON DELETE CASCADE",
    ),
    (
        "access_lists.access_lists_inherits_fkey",
        "FOREIGN KEY (workspace_id, space_id, inherits_from) REFERENCES access_lists(workspace_id, space_id, id) DEFERRABLE INITIALLY DEFERRED",
    ),
    (
        "access_lists.access_lists_last_owner_id_fkey",
        "FOREIGN KEY (last_owner_id) REFERENCES users(id) ON DELETE SET NULL",
    ),
    (
        "access_lists.access_lists_nearest_list",
        "CREATE CONSTRAINT TRIGGER access_lists_nearest_list AFTER INSERT OR DELETE OR UPDATE OF id, space_id, page_id, inherits_from ON public.access_lists DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION access_lists_nearest_list()",
    ),
    (
        "access_lists.access_lists_page_fkey",
        "FOREIGN KEY (workspace_id, space_id, page_id) REFERENCES pages(workspace_id, space_id, id) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED",
    ),
    (
        "access_lists.access_lists_space_fkey",
        "FOREIGN KEY (workspace_id, space_id) REFERENCES spaces(workspace_id, id) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED",
    ),
    (
        "access_lists.access_lists_workspace_id_fkey",
        "FOREIGN KEY (workspace_id) REFERENCES workspaces(id) ON DELETE CASCADE",
    ),
    (
        "files.files_blob_fkey",
        "FOREIGN KEY (workspace_id, blob_id) REFERENCES blobs(workspace_id, id)",
    ),
    (
        "files.files_created_by_fkey",
        "FOREIGN KEY (created_by) REFERENCES users(id) ON DELETE SET NULL",
    ),
    (
        "files.files_page_fkey",
        "FOREIGN KEY (workspace_id, page_id) REFERENCES pages(workspace_id, id) ON DELETE CASCADE",
    ),
    (
        "invites.invites_accepted_by_fkey",
        "FOREIGN KEY (accepted_by) REFERENCES users(id) ON DELETE SET NULL",
    ),
    (
        "invites.invites_created_by_fkey",
        "FOREIGN KEY (created_by) REFERENCES users(id) ON DELETE SET NULL",
    ),
    (
        "invites.invites_page_fkey",
        "FOREIGN KEY (workspace_id, page_id) REFERENCES pages(workspace_id, id) ON DELETE CASCADE",
    ),
    (
        "invites.invites_workspace_id_fkey",
        "FOREIGN KEY (workspace_id) REFERENCES workspaces(id) ON DELETE CASCADE",
    ),
    (
        "page_favorites.page_favorites_member_fkey",
        "FOREIGN KEY (workspace_id, user_id) REFERENCES memberships(workspace_id, user_id) ON DELETE CASCADE",
    ),
    (
        "page_favorites.page_favorites_page_fkey",
        "FOREIGN KEY (workspace_id, page_id) REFERENCES pages(workspace_id, id) ON DELETE CASCADE",
    ),
    (
        "page_visits.page_visits_member_fkey",
        "FOREIGN KEY (workspace_id, user_id) REFERENCES memberships(workspace_id, user_id) ON DELETE CASCADE",
    ),
    (
        "page_visits.page_visits_page_fkey",
        "FOREIGN KEY (workspace_id, page_id) REFERENCES pages(workspace_id, id) ON DELETE CASCADE",
    ),
    (
        "pages.pages_access_list_fkey",
        "FOREIGN KEY (workspace_id, space_id, access_list_id) REFERENCES access_lists(workspace_id, space_id, id) DEFERRABLE INITIALLY DEFERRED",
    ),
    (
        "pages.pages_count_anew",
        "CREATE TRIGGER pages_count_anew BEFORE INSERT OR UPDATE OF parent_id, space_id, access_list_id ON public.pages FOR EACH STATEMENT EXECUTE FUNCTION pages_count_anew()",
    ),
    (
        "pages.pages_created_by_fkey",
        "FOREIGN KEY (created_by) REFERENCES users(id) ON DELETE SET NULL",
    ),
    (
        "pages.pages_nearest_list_changed",
        "CREATE CONSTRAINT TRIGGER pages_nearest_list_changed AFTER UPDATE OF parent_id, space_id, access_list_id ON public.pages DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN ((((old.parent_id IS DISTINCT FROM new.parent_id) OR (old.space_id IS DISTINCT FROM new.space_id)) OR (old.access_list_id IS DISTINCT FROM new.access_list_id))) EXECUTE FUNCTION pages_nearest_list()",
    ),
    (
        "pages.pages_nearest_list_new",
        "CREATE CONSTRAINT TRIGGER pages_nearest_list_new AFTER INSERT ON public.pages DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION pages_nearest_list()",
    ),
    (
        "pages.pages_new_search_version",
        "CREATE TRIGGER pages_new_search_version BEFORE UPDATE OF title, other_names, icon, space_id, parent_id, access_list_id, trashed_at, created_by, updated_at ON public.pages FOR EACH ROW WHEN ((((((((((old.title IS DISTINCT FROM new.title) OR (old.other_names IS DISTINCT FROM new.other_names)) OR (old.icon IS DISTINCT FROM new.icon)) OR (old.space_id IS DISTINCT FROM new.space_id)) OR (old.parent_id IS DISTINCT FROM new.parent_id)) OR (old.access_list_id IS DISTINCT FROM new.access_list_id)) OR (old.trashed_at IS DISTINCT FROM new.trashed_at)) OR (old.created_by IS DISTINCT FROM new.created_by)) OR (old.updated_at IS DISTINCT FROM new.updated_at))) EXECUTE FUNCTION pages_new_search_version()",
    ),
    (
        "pages.pages_parent_fkey",
        "FOREIGN KEY (workspace_id, space_id, parent_id) REFERENCES pages(workspace_id, space_id, id) DEFERRABLE INITIALLY DEFERRED",
    ),
    (
        "pages.pages_space_fkey",
        "FOREIGN KEY (workspace_id, space_id) REFERENCES spaces(workspace_id, id) DEFERRABLE INITIALLY DEFERRED",
    ),
    (
        "pages.pages_take_their_names_along",
        "CREATE TRIGGER pages_take_their_names_along AFTER DELETE ON public.pages REFERENCING OLD TABLE AS gone FOR EACH STATEMENT EXECUTE FUNCTION pages_take_their_names_along()",
    ),
    (
        "pages.pages_trash_root_fkey",
        "FOREIGN KEY (workspace_id, trash_root_id) REFERENCES pages(workspace_id, id) DEFERRABLE INITIALLY DEFERRED",
    ),
    (
        "pages.pages_trashed_by_fkey",
        "FOREIGN KEY (trashed_by) REFERENCES users(id) ON DELETE SET NULL",
    ),
    (
        "pages.pages_workspace_id_fkey",
        "FOREIGN KEY (workspace_id) REFERENCES workspaces(id) ON DELETE CASCADE",
    ),
    (
        "spaces.spaces_owner_fkey",
        "FOREIGN KEY (workspace_id, owner_id) REFERENCES memberships(workspace_id, user_id) ON DELETE SET NULL (owner_id)",
    ),
    (
        "spaces.spaces_workspace_id_fkey",
        "FOREIGN KEY (workspace_id) REFERENCES workspaces(id) ON DELETE CASCADE",
    ),
];

#[tokio::test]
async fn the_keys_that_access_rests_on_say_what_they_should() -> Result<()> {
    let db = TestDb::new().await?;
    let found: Vec<(String, String)> = sqlx::query_as(
        "SELECT * FROM (
           SELECT conrelid::regclass::text || '.' || conname AS name, pg_get_constraintdef(oid)
             FROM pg_constraint WHERE contype = 'f' AND conrelid::regclass::text = ANY($1)
           UNION ALL
           SELECT tgrelid::regclass::text || '.' || tgname, pg_get_triggerdef(oid)
             FROM pg_trigger
            WHERE NOT tgisinternal AND tgenabled = 'O' AND tgrelid::regclass::text = ANY($1)
         ) AS found ORDER BY name COLLATE \"C\"",
    )
    .bind(ACCESS.as_slice())
    .fetch_all(db.pool())
    .await?;
    let found: Vec<(&str, &str)> = found
        .iter()
        .map(|(name, definition)| (name.as_str(), definition.as_str()))
        .collect();
    assert_eq!(found, DEFINITIONS);
    db.close().await
}
