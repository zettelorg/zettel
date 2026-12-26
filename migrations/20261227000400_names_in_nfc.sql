-- One spelling for what people call things. Unicode has two for an "é": one character, or an "e" with an accent
-- behind it, as macOS writes the names of files. They look the same and are different to Postgres. The server now
-- composes every name and title that it is given and that it shows (NFC), so what is stored has to be composed as
-- well: a title is changed only if it is still the one that the browser has seen.

-- A few letters are longer when they are composed, and the server reads nothing that is over its limit.
CREATE FUNCTION composed(raw TEXT, most INTEGER) RETURNS TEXT LANGUAGE sql IMMUTABLE
    RETURN rtrim(left(normalize(raw, NFC), most));

UPDATE users SET display_name = composed(display_name, 100) WHERE display_name IS NOT NFC NORMALIZED;
UPDATE workspaces SET name = composed(name, 100) WHERE name IS NOT NFC NORMALIZED;
UPDATE spaces SET name = composed(name, 100) WHERE name IS NOT NFC NORMALIZED;
UPDATE api_tokens SET name = composed(name, 100) WHERE name IS NOT NFC NORMALIZED;
UPDATE audit_log SET token_name = composed(token_name, 100) WHERE token_name IS NOT NFC NORMALIZED;
UPDATE token_activity SET token_name = composed(token_name, 100) WHERE token_name IS NOT NFC NORMALIZED;
UPDATE token_reads SET token_name = composed(token_name, 100) WHERE token_name IS NOT NFC NORMALIZED;
UPDATE page_revision SET title = composed(title, 500) WHERE title IS NOT NFC NORMALIZED;
UPDATE import_items SET title = composed(title, 500) WHERE title IS NOT NFC NORMALIZED;

-- Search reads these pages again, because their version changes with them.
UPDATE pages SET title = composed(title, 500) WHERE title IS NOT NFC NORMALIZED;
UPDATE pages SET other_names = ARRAY(
        SELECT composed(name, 200) FROM unnest(other_names) WITH ORDINALITY AS other (name, nth) ORDER BY nth)
    WHERE array_to_string(other_names, ' ') IS NOT NFC NORMALIZED;

-- A workspace has every group and every tag once, whatever the case of the name. Where there is one of each
-- spelling, the later one gets a number.
DO $$
DECLARE
    named TEXT;
    old RECORD;
    wanted TEXT;
    is_taken BOOLEAN;
BEGIN
    FOREACH named IN ARRAY ARRAY['groups', 'property_options'] LOOP
        FOR old IN EXECUTE format(
            'SELECT workspace_id, id, name FROM %I WHERE name IS NOT NFC NORMALIZED ORDER BY id', named)
        LOOP
            FOR nth IN 1..10000 LOOP
                wanted := CASE nth
                    WHEN 1 THEN composed(old.name, 100)
                    ELSE composed(old.name, 92) || ' (' || nth || ')'
                END;
                EXECUTE format(
                    'SELECT EXISTS (SELECT 1 FROM %I WHERE workspace_id = $1 AND id <> $2 AND lower(name) = lower($3))',
                    named) INTO is_taken USING old.workspace_id, old.id, wanted;
                EXIT WHEN NOT is_taken;
            END LOOP;
            EXECUTE format('UPDATE %I SET name = $3 WHERE workspace_id = $1 AND id = $2', named)
                USING old.workspace_id, old.id, wanted;
        END LOOP;
    END LOOP;
END
$$;

DROP FUNCTION composed(TEXT, INTEGER);
