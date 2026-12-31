-- When somebody leaves a workspace, `spaces_owner_fkey` takes them off the private space that was theirs, and Postgres looks
-- for it by its owner. `spaces_one_private_per_member` is for private spaces alone. Only those have an owner, but Postgres
-- does not conclude that from the check, so without this index it reads every space of the server for each one who leaves.
CREATE INDEX spaces_owner ON spaces (owner_id) WHERE owner_id IS NOT NULL;
