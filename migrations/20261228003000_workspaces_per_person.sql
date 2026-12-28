-- How many workspaces somebody who is no admin of the server can have made that still exist. Whether they may make
-- any is a setting of the server (`ZETTEL_NEW_WORKSPACES`), so this is one at least.
ALTER TABLE instance_settings
    ADD COLUMN workspaces_per_person INTEGER NOT NULL DEFAULT 3
        CONSTRAINT instance_settings_workspaces CHECK (workspaces_per_person BETWEEN 1 AND 1000000);

-- Whether whoever made it was an admin of the server at that moment. Until now nobody else could.
ALTER TABLE workspaces ADD COLUMN made_by_admin BOOLEAN NOT NULL DEFAULT FALSE;
UPDATE workspaces SET made_by_admin = TRUE;

-- How the admins of the server have let somebody in as more than a guest. Only then they make workspaces.
-- 'as_member': as a member of a workspace that an admin made, or by a rule for a group of the sign-in provider, also if
-- that is over. 'by_provider': they came through the provider by themselves, and no rule made only a guest of them.
-- NULL: neither. They are a guest, or somebody who is no admin let them into a workspace.
ALTER TABLE users
    ADD COLUMN let_in TEXT CONSTRAINT users_let_in_check CHECK (let_in IN ('as_member', 'by_provider'));

-- What there is to know about the accounts so far. Every workspace is one that an admin made.
UPDATE users u SET let_in = 'as_member'
 WHERE EXISTS (SELECT 1 FROM memberships m WHERE m.user_id = u.id AND m.role <> 'guest')
    OR EXISTS (SELECT 1 FROM workspaces w WHERE w.created_by = u.id)
    OR EXISTS (SELECT 1 FROM audit_log l
                WHERE l.subject_id = u.id
                  AND (l.action IN ('member_role_changed', 'member_role_changed_by_group', 'owner_recovered')
                       -- 'guest', or 'guest (staff=wiki:guest)' with the rule that did it.
                       OR (l.action IN ('member_joined', 'member_joined_by_group') AND l.detail !~ '^guest( |$)')));
-- An invite makes the account and the membership in one transaction, and so at the same moment.
UPDATE users u SET let_in = 'by_provider'
 WHERE let_in IS NULL
   AND EXISTS (SELECT 1 FROM instance_audit_log i WHERE i.subject_id = u.id AND i.action = 'sso_account_created')
   AND NOT EXISTS (SELECT 1 FROM memberships m WHERE m.user_id = u.id AND m.joined_at = u.created_at)
   AND NOT EXISTS (SELECT 1 FROM membership_rules r WHERE r.user_id = u.id)
   AND NOT EXISTS (SELECT 1 FROM audit_log l
                    WHERE l.subject_id = u.id
                      AND (l.action = 'member_joined_by_group'
                           OR (l.action = 'member_joined' AND l.at = u.created_at)));
