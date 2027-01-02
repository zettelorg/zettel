-- A public link can show the columns and values of the databases below its page as well. No link that is there does: somebody has
-- to choose it.
ALTER TABLE public_links DROP CONSTRAINT public_links_shows_check;
ALTER TABLE public_links ADD CONSTRAINT public_links_shows_check
    CHECK (shows IN ('page', 'page_and_below', 'page_below_and_values'));
