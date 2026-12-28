-- What a rule of single sign-on (`ZETTEL_OIDC_WORKSPACES`) has given somebody, one line for each group of the provider.
-- A membership with a line here is the work of rules, and its role is the highest one in its lines. One without was
-- given by a person, as all are that exist when this runs, and no rule touches it.
CREATE TABLE membership_rules (
    workspace_id UUID NOT NULL,
    user_id UUID NOT NULL,
    provider_group TEXT NOT NULL, -- as the provider writes it; '*' is everyone
    role TEXT NOT NULL CONSTRAINT membership_rules_role_check CHECK (role IN ('admin', 'member', 'guest')),
    -- Whether the rule takes it away again from somebody who is no longer in the group. As it was when the rule was
    -- last looked at, for one that is not in the settings any more.
    follows BOOLEAN NOT NULL,
    PRIMARY KEY (workspace_id, user_id, provider_group),
    CONSTRAINT membership_rules_member_fkey FOREIGN KEY (workspace_id, user_id) REFERENCES memberships ON DELETE CASCADE
);
