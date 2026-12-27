-- How many workspaces somebody who is no admin of the server can have made that still exist. Whether they may make
-- any is a setting of the server (`ZETTEL_NEW_WORKSPACES`), so this is one at least.
ALTER TABLE instance_settings
    ADD COLUMN workspaces_per_person INTEGER NOT NULL DEFAULT 3
        CONSTRAINT instance_settings_workspaces CHECK (workspaces_per_person BETWEEN 1 AND 1000000);
