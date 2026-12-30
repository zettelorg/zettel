-- Properties of every kind, and databases: a page whose subpages are its rows.
--
-- Until now there was one property in a workspace, its tags. Now a property has a type and a home (the workspace or
-- one database), and a value of it is a row of `property_values` with the one column of its type filled.
-- Nothing changes about `pages`.

-- A page with a row here is a database, and the pages directly in it are its rows. That is all there is to a row:
-- nothing is stored about it a second time.
CREATE TABLE databases (
    workspace_id UUID NOT NULL,
    page_id UUID NOT NULL,
    PRIMARY KEY (workspace_id, page_id),
    -- The nil UUID stands for the workspace where a property says its home (`properties.home`), so no database has it.
    CONSTRAINT databases_page_check CHECK (page_id <> '00000000-0000-0000-0000-000000000000'),
    CONSTRAINT databases_page_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES pages ON DELETE CASCADE
);

-- How texts are compared: as Unicode folds them, with no table of our own. A letter is taken apart (NFKD), its case
-- is folded, and the marks that were set on it (U+0300 to U+036F) are dropped. So "É" is "e", "ß" is "ss", and "й"
-- is "и", which Unicode composes of a letter and a mark. "ø", "ł", "đ" and "æ" are letters of their own: they stay.
-- Everything it calls is built into Postgres, and none of it goes by the locale of the database. It is for what a
-- filter of a database compares and sorts, which happens here, and for holding the names of properties apart. Search
-- and the names of tags are folded by another rule, in the server (`zettel_text`), which is for finding words.
-- Nothing that one of them folded is compared with something that the other folded.
-- It takes the letters apart before it folds their case: some are capitals only then, as the "H" of "㎑" is.
-- A text of marks alone folds to the empty text. It is a value all the same: whether a page has one is asked of its
-- row, never of what is folded.
--
-- NEVER replace this function in place. What it made is stored (`property_values.folded_value`) and indexed
-- (`property_values_text`, `properties_name_key`), and `CREATE OR REPLACE` would leave all of it as the old rule made
-- it, without a word. Another rule is a function with another name, and a migration that makes the column and the
-- indexes anew.
CREATE FUNCTION folded(words TEXT) RETURNS TEXT LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE
    RETURN regexp_replace(casefold(normalize(words, NFKD) COLLATE pg_unicode_fast), '[\u0300-\u036f]', '', 'g');
-- How texts are ordered: by their first 100 characters, folded. It cuts before it folds: folding 2,000 characters to
-- keep 100 of them took 51 µs a text, and this takes 4.
CREATE FUNCTION sort_key(words TEXT) RETURNS TEXT LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE
    RETURN left(folded(left(words, 100)), 100);

ALTER TABLE properties
    DROP CONSTRAINT properties_type_check,
    ADD CONSTRAINT properties_type_check CHECK (type IN
        ('text', 'number', 'checkbox', 'date', 'select', 'multi_select', 'person', 'relation', 'url')),
    -- NULL: of the workspace. Else its home is a database that is there. In the trash the page of a database keeps its
    -- row, so nothing happens to its properties, and it comes back with all of them. When it is deleted for good they
    -- go with it, and so does every value of them, also on a page that was moved out of the database before.
    ADD COLUMN database_id UUID,
    -- The home once more, as a key can compare it: the nil UUID is the workspace. A column of a database points here.
    ADD COLUMN home UUID NOT NULL
        GENERATED ALWAYS AS (coalesce(database_id, '00000000-0000-0000-0000-000000000000')) STORED,
    ADD COLUMN points_at UUID, -- of a relation: the database whose rows are offered first. A hint, no rule
    ADD COLUMN deleted_at TIMESTAMPTZ, -- can be brought back for 30 days, then it goes in steps
    ADD CONSTRAINT properties_id_type_key UNIQUE (workspace_id, id, type), -- target of the key of a value
    ADD CONSTRAINT properties_id_home_key UNIQUE (workspace_id, id, home), -- target of the key of a column
    ADD CONSTRAINT properties_home_fkey FOREIGN KEY (workspace_id, database_id) REFERENCES databases ON DELETE CASCADE,
    ADD CONSTRAINT properties_points_check CHECK (points_at IS NULL OR type = 'relation'),
    ADD CONSTRAINT properties_tags_check
        CHECK (role IS NULL OR (type = 'multi_select' AND database_id IS NULL AND deleted_at IS NULL)),
    -- The tags of a workspace are made with its first tag, and are called "Tags". That name is theirs before:
    -- another property of the workspace with it would keep the first tag from being made.
    ADD CONSTRAINT properties_tags_name_check CHECK (role IS NOT NULL OR database_id IS NOT NULL OR folded(name) <> 'tags'),
    ADD CONSTRAINT properties_points_fkey FOREIGN KEY (workspace_id, points_at) REFERENCES databases ON DELETE SET NULL (points_at);
-- One name in one home, as `folded` makes it: whatever its case, its accents and the width of its letters. Not by
-- `lower`, which goes by the locale of the database: in one made with `C` it held "École" and "école" apart.
DROP INDEX properties_name_key;
CREATE UNIQUE INDEX properties_name_key ON properties (database_id, folded(name), workspace_id) NULLS NOT DISTINCT WHERE deleted_at IS NULL;
-- For `properties_home_fkey`: the key above is for the properties that are not deleted, so a database that goes would
-- read all properties of the server to find its own.
CREATE INDEX properties_home ON properties (database_id) WHERE database_id IS NOT NULL;
CREATE INDEX properties_points ON properties (points_at) WHERE points_at IS NOT NULL;
CREATE INDEX properties_deleted ON properties (deleted_at) WHERE deleted_at IS NOT NULL;

ALTER TABLE property_values
    ADD COLUMN type TEXT NOT NULL DEFAULT 'multi_select', -- of the property, which the key below holds it to
    ADD COLUMN text_value TEXT CONSTRAINT property_values_text_check CHECK (char_length(text_value) BETWEEN 1 AND 2048),
    -- The same text as "contains" compares it. Postgres makes it, so the two cannot differ.
    ADD COLUMN folded_value TEXT GENERATED ALWAYS AS (folded(text_value)) STORED,
    ADD COLUMN number_value DOUBLE PRECISION
        CONSTRAINT property_values_number_check CHECK (number_value NOT IN ('NaN', 'Infinity', '-Infinity')),
    ADD COLUMN first_day DATE,
    ADD COLUMN last_day DATE CONSTRAINT property_values_days_check CHECK (last_day IS NULL OR (first_day IS NOT NULL AND last_day > first_day)),
    -- A day is one that a `Day` of the API can say, from `0000-01-01` to `9999-12-31`: none is `infinity`.
    ADD CONSTRAINT property_values_day_check CHECK (
        first_day BETWEEN DATE '0001-01-01 BC' AND DATE '9999-12-31'
        AND last_day BETWEEN DATE '0001-01-01 BC' AND DATE '9999-12-31'),
    ADD COLUMN person_id UUID REFERENCES users ON DELETE CASCADE,
    ADD COLUMN target_page_id UUID,
    DROP CONSTRAINT property_values_option_check,
    -- An empty value has no row. A checkbox has one if it is ticked. `slot` as before: what is in it for a type that holds
    -- several, the nil UUID for one that holds one.
    ADD CONSTRAINT property_values_one_check CHECK (
        num_nonnulls(option_id, text_value, number_value, first_day, person_id, target_page_id) = (type <> 'checkbox')::int),
    ADD CONSTRAINT property_values_shape_check CHECK (CASE type
        WHEN 'multi_select' THEN option_id IS NOT NULL AND slot = option_id
        WHEN 'person' THEN person_id IS NOT NULL AND slot = person_id
        WHEN 'relation' THEN target_page_id IS NOT NULL AND slot = target_page_id
        ELSE slot = '00000000-0000-0000-0000-000000000000' AND CASE type
            WHEN 'select' THEN option_id IS NOT NULL
            WHEN 'text' THEN text_value IS NOT NULL
            WHEN 'url' THEN text_value IS NOT NULL
            WHEN 'number' THEN number_value IS NOT NULL
            WHEN 'date' THEN first_day IS NOT NULL
            WHEN 'checkbox' THEN TRUE
            ELSE FALSE END END),
    ADD CONSTRAINT property_values_type_fkey FOREIGN KEY (workspace_id, property_id, type)
        REFERENCES properties (workspace_id, id, type) ON DELETE CASCADE,
    ADD CONSTRAINT property_values_target_fkey FOREIGN KEY (workspace_id, target_page_id) REFERENCES pages ON DELETE CASCADE;

DROP INDEX property_values_option;
CREATE INDEX property_values_option ON property_values (option_id, page_id) WHERE option_id IS NOT NULL;
CREATE INDEX property_values_property ON property_values (property_id, page_id);
CREATE INDEX property_values_text ON property_values (property_id, sort_key(text_value) COLLATE "C", page_id) WHERE text_value IS NOT NULL;
CREATE INDEX property_values_number ON property_values (property_id, number_value, page_id) WHERE number_value IS NOT NULL;
CREATE INDEX property_values_day ON property_values (property_id, first_day, page_id) WHERE first_day IS NOT NULL;
CREATE INDEX property_values_last_day ON property_values (property_id, last_day, page_id) WHERE last_day IS NOT NULL;
CREATE INDEX property_values_person ON property_values (person_id, property_id, page_id) WHERE person_id IS NOT NULL;
CREATE INDEX property_values_target ON property_values (target_page_id, property_id, page_id) WHERE target_page_id IS NOT NULL;

-- A column of a database is a property of that database or of the workspace, never of another database: `home` is
-- one of the two, and the key holds the property to it.
CREATE TABLE database_columns (
    workspace_id UUID NOT NULL, database_id UUID NOT NULL, property_id UUID NOT NULL,
    home UUID NOT NULL CONSTRAINT database_columns_home_check
        CHECK (home IN (database_id, '00000000-0000-0000-0000-000000000000')),
    position TEXT COLLATE "C" NOT NULL CONSTRAINT database_columns_position_check CHECK (char_length(position) BETWEEN 2 AND 200),
    PRIMARY KEY (workspace_id, database_id, property_id),
    CONSTRAINT database_columns_database_fkey FOREIGN KEY (workspace_id, database_id) REFERENCES databases ON DELETE CASCADE,
    CONSTRAINT database_columns_property_fkey FOREIGN KEY (workspace_id, property_id, home)
        REFERENCES properties (workspace_id, id, home) ON DELETE CASCADE
);
CREATE INDEX database_columns_property ON database_columns (property_id);

CREATE TABLE database_views (
    workspace_id UUID NOT NULL, id UUID NOT NULL, database_id UUID NOT NULL,
    name TEXT NOT NULL CONSTRAINT database_views_name_check CHECK (name = btrim(name) AND char_length(name) BETWEEN 1 AND 100),
    position TEXT COLLATE "C" NOT NULL CONSTRAINT database_views_position_check CHECK (char_length(position) BETWEEN 2 AND 200),
    -- `ViewSetup`. How something is shown is no value: nobody filters or sorts by it
    setup JSONB NOT NULL CONSTRAINT database_views_setup_check CHECK (jsonb_typeof(setup) = 'object'),
    version UUID NOT NULL, -- another one after each change, so that nobody saves over what they have not seen
    PRIMARY KEY (workspace_id, id),
    CONSTRAINT database_views_database_fkey FOREIGN KEY (workspace_id, database_id) REFERENCES databases ON DELETE CASCADE
);
CREATE INDEX database_views_database ON database_views (database_id);

ALTER TABLE done_changes
    DROP CONSTRAINT done_changes_made_kind_check,
    ADD CONSTRAINT done_changes_made_kind_check CHECK (made_kind IN (
        'page', 'copy', 'space', 'group', 'workspace', 'file', 'files', 'tag', 'import', 'invite', 'token',
        'public_link', 'ai_connection', 'thread', 'comment', 'ai_conversation', 'property', 'option', 'view'
    )); -- the list as it was, and three more. A database and a row are a 'page'.
