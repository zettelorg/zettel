-- How many workspaces somebody who is no admin of the server can have made that still exist. Whether they may make
-- any is a setting of the server (`ZETTEL_NEW_WORKSPACES`), so this is one at least.
ALTER TABLE instance_settings
    ADD COLUMN workspaces_per_person INTEGER NOT NULL DEFAULT 3
        CONSTRAINT instance_settings_workspaces CHECK (workspaces_per_person BETWEEN 1 AND 1000000);

-- Whether somebody was ever let in as more than a guest, because only then, or if nobody invited them at all, they make
-- workspaces. 'guest': the account was made by an invite as a guest, and that is all it has ever been. 'member': it has
-- been more than a guest somewhere, also if that is over. NULL: neither, as for somebody who came through the sign-in
-- provider by themselves.
ALTER TABLE users
    ADD COLUMN let_in_as TEXT CONSTRAINT users_let_in_as_check CHECK (let_in_as IN ('guest', 'member'));

-- What there is to know about the accounts so far.
UPDATE users u SET let_in_as = 'member'
 WHERE EXISTS (SELECT 1 FROM memberships m WHERE m.user_id = u.id AND m.role <> 'guest')
    OR EXISTS (SELECT 1 FROM workspaces w WHERE w.created_by = u.id)
    OR EXISTS (SELECT 1 FROM audit_log l
                WHERE l.subject_id = u.id
                  AND (l.action = 'member_role_changed'
                       OR (l.action IN ('member_joined', 'member_joined_by_group') AND l.detail <> 'guest')));
-- An invite makes the account and the membership in one transaction, and so at the same moment.
UPDATE users u SET let_in_as = 'guest'
 WHERE let_in_as IS NULL
   AND (EXISTS (SELECT 1 FROM memberships m WHERE m.user_id = u.id AND m.joined_at = u.created_at)
        OR EXISTS (SELECT 1 FROM audit_log l
                    WHERE l.subject_id = u.id AND l.action = 'member_joined' AND l.at = u.created_at));
