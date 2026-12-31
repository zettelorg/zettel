-- The address of a public link can always be shown again to somebody with full access to its page. A server
-- without a secret key has nothing to seal it with, so it keeps the secret of the address as it is.
ALTER TABLE public_links
    -- 64 hexadecimal digits. NULL: it is sealed in `address_sealed` instead, or, where that is NULL as well, it is
    -- kept nowhere: the link is from before this, and its address was shown once.
    ADD COLUMN address_plain TEXT
        CONSTRAINT public_links_address_plain_check CHECK (address_plain ~ '^[0-9a-f]{64}$'),
    ADD CONSTRAINT public_links_address_once_check CHECK (address_plain IS NULL OR address_sealed IS NULL);
