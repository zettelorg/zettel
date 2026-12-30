-- Rules about groups of the sign-in provider that admins of the server set in the browser. Those in the settings of the
-- server are not here, and count first.
CREATE TABLE sso_rules (
    id UUID PRIMARY KEY,
    gives TEXT NOT NULL CONSTRAINT sso_rules_gives_check CHECK (gives IN ('workspace', 'group')),
    provider_group TEXT NOT NULL CONSTRAINT sso_rules_group_check CHECK (char_length(provider_group) BETWEEN 1 AND 500),
    -- The address, as in the settings. While a rule names it, only an admin of the server makes a workspace with it.
    workspace_slug TEXT NOT NULL,
    -- 'workspace'
    role TEXT CONSTRAINT sso_rules_role_check CHECK (role IN ('admin', 'member', 'guest')),
    follows BOOLEAN,
    -- 'group': the group in the workspace, letter by letter.
    fills TEXT,
    made_by UUID REFERENCES users ON DELETE SET NULL,
    made_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT sso_rules_shape CHECK (
        (gives = 'workspace') = (role IS NOT NULL) AND (gives = 'workspace') = (follows IS NOT NULL)
        AND (gives = 'group') = (fills IS NOT NULL)),
    CONSTRAINT sso_rules_same_key UNIQUE NULLS NOT DISTINCT (gives, provider_group, workspace_slug, fills)
);
CREATE INDEX sso_rules_made_by ON sso_rules (made_by);

-- Which of the groups that are filled come from a rule above. NULL: from the settings.
ALTER TABLE sso_group_rules ADD COLUMN rule_id UUID REFERENCES sso_rules ON DELETE CASCADE;
CREATE INDEX sso_group_rules_rule ON sso_group_rules (rule_id);

-- The groups that the provider named last for somebody, for showing what a rule would do. Nobody gets or loses anything
-- because of them: for that the provider is asked. NULL: it has not named any since this is kept.
ALTER TABLE identities ADD COLUMN provider_groups TEXT[];
