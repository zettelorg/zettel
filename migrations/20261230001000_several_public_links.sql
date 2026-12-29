-- Several public links for one page, each with a name of its own, and an address that can be shown again.

ALTER TABLE public_links
    -- One link a page was the rule. How many a page may have is counted by whoever makes one, under the lock of
    -- the workspace (`crates/db/src/public/manage.rs`).
    DROP CONSTRAINT public_links_page_key,
    -- What tells the links of one page apart, for the people who made them. NULL: it has none.
    ADD COLUMN name TEXT
        CONSTRAINT public_links_name_check CHECK (char_length(name) BETWEEN 1 AND 100),
    -- The secret of the address, sealed with the secret key of the server, which is not in the database: a
    -- nonce, the ciphertext and its tag. It is only for showing the address again to somebody with full access
    -- to the page. A visitor is found by `secret_sha256`, as before. NULL: the address was shown once, when it
    -- was made, and is kept nowhere. That is so for every link from before this, and on a server without a
    -- secret key.
    ADD COLUMN address_sealed BYTEA
        CONSTRAINT public_links_address_sealed_check CHECK (octet_length(address_sealed) = 92);

-- The unique key was also how the links of a page were found.
CREATE INDEX public_links_page ON public_links (workspace_id, page_id);
