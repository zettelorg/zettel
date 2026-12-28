-- Groups of a workspace that a group of the sign-in provider fills (`ZETTEL_OIDC_GROUPS`).

-- The provider's group because of which somebody is in the group here. NULL: a person put them in, as with everybody
-- who is in one when this runs.
ALTER TABLE group_members ADD COLUMN provider_group TEXT;

-- The rules as they are in the settings of the server, which writes them here at each start. A group that one of them
-- names, letter by letter, cannot be renamed, deleted or added to by hand.
CREATE TABLE sso_group_rules (
    workspace_slug TEXT NOT NULL,
    group_name TEXT NOT NULL,
    provider_group TEXT NOT NULL,
    PRIMARY KEY (workspace_slug, group_name, provider_group)
);
