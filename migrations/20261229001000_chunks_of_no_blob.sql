-- Chunks that nobody would ever delete, on a server that has run 0.1.1 or older.
--
-- Such a server could take a blob off the list of those that are gone (`dropped_blobs`) while chunks of it were
-- left: when it was stopped in the middle of deleting them, and the next one began with the same blobs while
-- Postgres was still at a statement of the first. Those chunks belong to no blob and count for no workspace.
-- Nobody can read them, and nothing looked for them: they only take room.
--
-- This puts their blobs back on the list, and the server deletes them like all the others. From now on a blob
-- comes off the list only by a statement that sees no chunk of it, so there are no new ones.
--
-- One statement, so it sees one moment: a chunk is stored only while its blob is there, and a blob goes on the
-- list in the transaction that deletes it. A chunk without a blob is therefore on the list or lost.
INSERT INTO dropped_blobs (workspace_id, blob_id, store_id)
SELECT DISTINCT c.workspace_id, c.blob_id, (SELECT min(id) FROM blob_stores WHERE kind = 'postgres')
  FROM blob_chunks c
 WHERE NOT EXISTS (SELECT 1 FROM blobs b WHERE b.workspace_id = c.workspace_id AND b.id = c.blob_id)
ON CONFLICT DO NOTHING;
