-- People and groups that the sign-in provider tells this server about by itself (SCIM 2.0). `crates/db/src/sso/scim` says
-- what follows from each.

-- That it may, and with what: one secret, which an admin of the server made.
CREATE TABLE scim_access (
    singleton BOOLEAN PRIMARY KEY DEFAULT TRUE CONSTRAINT scim_access_singleton CHECK (singleton),
    issuer TEXT NOT NULL, -- of the provider that it is for. It opens nothing for another one
    token_sha256 BYTEA NOT NULL CONSTRAINT scim_access_token CHECK (octet_length(token_sha256) = 32),
    -- The one before, which is good until the provider has used the new one.
    old_token_sha256 BYTEA CONSTRAINT scim_access_old_token CHECK (octet_length(old_token_sha256) = 32),
    made_by UUID REFERENCES users ON DELETE SET NULL,
    made_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_used_at TIMESTAMPTZ,
    -- When the provider last began to go through all that it has: it reads the whole list first. NULL: never seen.
    round_at TIMESTAMPTZ,
    -- The last of these that this server has drawn its conclusions from.
    settled_round_at TIMESTAMPTZ
);
CREATE INDEX scim_access_made_by ON scim_access (made_by);

-- Somebody as the provider describes them. The account is the one that is connected to this person there (`identities`), if
-- there is any. An address alone connects nobody.
CREATE TABLE scim_people (
    id UUID PRIMARY KEY,
    issuer TEXT NOT NULL,
    subject TEXT NOT NULL CONSTRAINT scim_people_subject_check CHECK (char_length(subject) BETWEEN 1 AND 255),
    user_name TEXT NOT NULL CONSTRAINT scim_people_user_name_check CHECK (char_length(user_name) BETWEEN 1 AND 255),
    name TEXT,
    email TEXT,
    is_active BOOLEAN NOT NULL,
    -- FALSE once the provider has deleted them: it finds them no more, and this server still knows that they are gone.
    is_listed BOOLEAN NOT NULL DEFAULT TRUE,
    -- An admin has enabled the account although the provider says that they are not active. Until it says that they are.
    is_overruled BOOLEAN NOT NULL DEFAULT FALSE,
    made_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- When the provider last sent them. In a full synchronisation it sends everybody.
    sent_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- An admin has said that they are there, although the provider had not sent them. Until it sends them again.
    vouched_at TIMESTAMPTZ,
    -- When the list last suspended them, and when leaving a group last cost them something. Of either there may be only so
    -- many within an hour.
    suspended_at TIMESTAMPTZ,
    lost_at TIMESTAMPTZ,
    -- One too many: they keep their account until an admin has decided. Says nothing once they are active again.
    is_held BOOLEAN NOT NULL DEFAULT FALSE,
    -- The same for groups that they have left: they keep what those gave, and since when that is so. Says nothing about a
    -- group that the provider has named since.
    held_groups TEXT[] NOT NULL DEFAULT '{}',
    held_groups_at TIMESTAMPTZ,
    -- Groups in which the list does not have them, although they have something because of them. An admin has said that they
    -- keep it. Until the provider says something about the group.
    vouched_groups TEXT[] NOT NULL DEFAULT '{}',
    CONSTRAINT scim_people_held_groups_check CHECK (held_groups_at IS NOT NULL OR held_groups = '{}'),
    CONSTRAINT scim_people_subject_key UNIQUE (issuer, subject),
    CONSTRAINT scim_people_gone_check CHECK (is_listed OR NOT is_active)
);

CREATE TABLE scim_groups (
    id UUID PRIMARY KEY,
    issuer TEXT NOT NULL,
    external_id TEXT CONSTRAINT scim_groups_external_id_check CHECK (char_length(external_id) BETWEEN 1 AND 255),
    -- As in the tokens of the provider, and in the rules.
    name TEXT NOT NULL CONSTRAINT scim_groups_name_check CHECK (char_length(name) BETWEEN 1 AND 500),
    -- When the provider last wrote it, or read it to compare the members with its own.
    checked_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT scim_groups_external_id_key UNIQUE (issuer, external_id)
);

CREATE TABLE scim_members (
    group_id UUID NOT NULL REFERENCES scim_groups ON DELETE CASCADE,
    person_id UUID NOT NULL REFERENCES scim_people ON DELETE CASCADE,
    PRIMARY KEY (group_id, person_id)
);
CREATE INDEX scim_members_person ON scim_members (person_id);

-- Since when the rules have to be looked at for somebody, because of what the provider has said by itself. A server that
-- stops in between goes on with it.
ALTER TABLE identities
    -- The list made the account. Whoever it is for has it only once they have signed in (`last_used_at`).
    ADD COLUMN made_by_list BOOLEAN NOT NULL DEFAULT FALSE,
    -- Those of `provider_groups` that are only known from before: the person was off the list, or the provider has never
    -- said. What such a group has given stays, and it gives nothing new.
    ADD COLUMN old_groups TEXT[] NOT NULL DEFAULT '{}',
    -- When the person's own sign-in, or an answer about them, last named their groups.
    ADD COLUMN groups_named_at TIMESTAMPTZ,
    ADD COLUMN follow_due_at TIMESTAMPTZ,
    -- When the list last said something about their groups. What the provider said before, and is only heard now, is older.
    ADD COLUMN groups_said_at TIMESTAMPTZ;
CREATE INDEX identities_follow_due ON identities (follow_due_at) WHERE follow_due_at IS NOT NULL;

-- What somebody has because of a group is asked for everybody on the list.
CREATE INDEX membership_rules_user ON membership_rules (user_id);
CREATE INDEX group_members_filled ON group_members (user_id) WHERE provider_group IS NOT NULL;

-- Whoever has disconnected their account from somebody at the provider, or used a reset link, which does so too. The list
-- makes no second account for that person.
CREATE TABLE sso_disconnected (
    issuer TEXT NOT NULL,
    subject TEXT NOT NULL,
    user_id UUID NOT NULL REFERENCES users ON DELETE CASCADE,
    PRIMARY KEY (issuer, subject)
);
CREATE INDEX sso_disconnected_user ON sso_disconnected (user_id);

-- Accounts that the list had made and nobody had used, whose person has connected another one. They are disabled, and
-- have to leave the workspaces that they are in, one by one.
CREATE TABLE sso_given_up (
    user_id UUID PRIMARY KEY REFERENCES users ON DELETE CASCADE,
    for_user_id UUID REFERENCES users ON DELETE SET NULL
);
CREATE INDEX sso_given_up_for ON sso_given_up (for_user_id);
