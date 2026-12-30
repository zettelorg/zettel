-- The pages that link to a page are listed in the order of their ids, a hundred at a time. With the page that has the link
-- in the index, Postgres reads those hundred there and stops. Without it, it reads every link to that page first, and a page
-- that all others name has as many as there are pages.
DROP INDEX page_link_target;
CREATE INDEX page_link_target ON page_link (target_page_id, source_page_id, workspace_id);
