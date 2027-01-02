//! What is stored of one writer, as lines: the database has to come to what the book says.

/// Of the space `$1`, and the groups and tags whose names begin with `$2`: one line for each thing that is stored.
pub(super) const PICTURE: &str = "
    SELECT p.title || ' in ' || coalesce(above.title, 'the space') || ', '
        || CASE WHEN l.page_id IS DISTINCT FROM p.id THEN 'inherits'
                WHEN l.inherits_from IS NULL THEN 'restricted' ELSE 'extended' END
        || ', trashed with ' || coalesce(root.title, 'nothing')
      FROM pages p
      JOIN access_lists l ON l.id = p.access_list_id
      LEFT JOIN pages above ON above.id = p.parent_id
      LEFT JOIN pages root ON root.id = p.trash_root_id
     WHERE p.space_id = $1::uuid
    UNION ALL
    SELECT 'file ' || f.name || ' on ' || p.title || CASE
           WHEN b.size_bytes = (SELECT sum(octet_length(c.data)) FROM blob_chunks c WHERE c.blob_id = b.id)
           THEN ', whole' ELSE ', in part' END
      FROM files f JOIN pages p ON p.id = f.page_id JOIN blobs b ON b.id = f.blob_id
     WHERE p.space_id = $1::uuid
    UNION ALL
    -- A thread about words is there once its mark is stored, and the document of its page has the mark, which
    -- names the thread. One whose mark was never stored is not there, and nothing of it counts.
    SELECT 'comment ' || (c.body -> 0 ->> 'text') || ' on ' || p.title || ', told '
        || (SELECT count(*) FROM notifications n WHERE n.workspace_id = c.workspace_id AND n.comment_id = c.id)
        || CASE WHEN t.anchor = 'page' THEN ''
                WHEN t.anchor = 'placing' THEN ', not there, with a mark'
                WHEN mark.is_stored THEN ', on its words' ELSE ', on words without a mark' END
      FROM comments c JOIN pages p ON p.id = c.page_id
      JOIN comment_threads t ON t.workspace_id = c.workspace_id AND t.id = c.thread_id
      CROSS JOIN LATERAL (
           SELECT EXISTS (
               SELECT FROM page_doc d
                WHERE d.page_id = p.id
                  AND (position(t.id::text IN encode(d.snapshot, 'escape')) > 0 OR EXISTS (
                       SELECT FROM page_doc_update u
                        WHERE u.page_id = d.page_id AND u.generation = d.generation AND u.seq > d.snapshot_seq
                          AND position(t.id::text IN encode(u.data, 'escape')) > 0))) AS is_stored) mark
     WHERE p.space_id = $1::uuid AND (t.anchor <> 'placing' OR mark.is_stored)
    UNION ALL
    -- A document has the words as they are, between other bytes.
    SELECT 'text ' || line[1] || ' on ' || p.title
      FROM pages p JOIN page_doc d ON d.page_id = p.id
      CROSS JOIN LATERAL (
           SELECT encode(d.snapshot, 'escape') AS bytes
           UNION ALL
           SELECT encode(u.data, 'escape') FROM page_doc_update u
            WHERE u.page_id = d.page_id AND u.generation = d.generation AND u.seq > d.snapshot_seq) kept
      CROSS JOIN LATERAL regexp_matches(kept.bytes, '(' || $2 || '-[0-9]+) is a line', 'g') line
     WHERE p.space_id = $1::uuid
    UNION ALL
    SELECT 'version ' || r.name || ' of ' || p.title FROM page_revision r JOIN pages p ON p.id = r.page_id
     WHERE p.space_id = $1::uuid AND r.name IS NOT NULL
    UNION ALL
    SELECT 'public ' || p.title FROM public_links l JOIN pages p ON p.id = l.page_id
     WHERE p.space_id = $1::uuid
    UNION ALL
    SELECT 'group ' || name FROM groups WHERE starts_with(name, $2 || '-')
    UNION ALL
    SELECT 'logged ' || detail FROM audit_log
     WHERE action = 'group_created' AND starts_with(detail, $2 || '-')
    UNION ALL
    SELECT 'tag ' || name FROM property_options WHERE starts_with(name, $2 || '-')
    UNION ALL
    SELECT 'tag ' || o.name || ' on ' || p.title FROM property_values v
      JOIN property_options o ON o.id = v.option_id
      JOIN pages p ON p.id = v.page_id
     WHERE p.space_id = $1::uuid
    UNION ALL
    SELECT 'database ' || p.title
        || ', ' || (SELECT count(*) FROM database_columns c WHERE c.database_id = p.id)
        || ' columns, ' || (SELECT count(*) FROM database_views v WHERE v.database_id = p.id) || ' views'
      FROM databases d JOIN pages p ON p.id = d.page_id
     WHERE p.space_id = $1::uuid
    UNION ALL
    SELECT 'effort ' || v.number_value::int || ' on ' || p.title || ' of ' || home.title
      FROM property_values v JOIN properties t ON t.id = v.property_id AND t.name = 'Effort'
      JOIN pages p ON p.id = v.page_id JOIN pages home ON home.id = t.database_id
     WHERE p.space_id = $1::uuid AND home.space_id = $1::uuid
    UNION ALL
    -- A document names a view of a database nowhere but where it shows the rows, and a view belongs to one database.
    SELECT 'rows of ' || home.title || ' on ' || p.title
      FROM database_views v JOIN pages home ON home.id = v.database_id
      JOIN pages p ON p.workspace_id = v.workspace_id JOIN page_doc d ON d.page_id = p.id
     WHERE p.space_id = $1::uuid
       AND (position(v.id::text IN encode(d.snapshot, 'escape')) > 0 OR EXISTS (
            SELECT FROM page_doc_update u
             WHERE u.page_id = d.page_id AND u.generation = d.generation AND u.seq > d.snapshot_seq
               AND position(v.id::text IN encode(u.data, 'escape')) > 0))";
