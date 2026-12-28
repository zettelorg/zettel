-- The name that the account has from the provider. The account's own name follows the provider for as long as the two
-- are the same: once somebody has chosen another one here, they never are. NULL: the account has its name from
-- somebody here, or nobody knows. For the second, the next sign-in finds out: if the provider says the same name, it is
-- from there.
ALTER TABLE identities
    ADD COLUMN name TEXT CONSTRAINT identities_name_check CHECK (char_length(name) BETWEEN 1 AND 100);
