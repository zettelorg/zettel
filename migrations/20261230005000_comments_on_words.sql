-- A thread of comments about words of a page is written before its words are marked, and is there once they
-- are. Until then it is 'placing': a state of its own, which no statement can take for a thread that has lost
-- its words, and which nothing that reads a thread for somebody knows as what a thread is about.
ALTER TABLE comment_threads
    DROP CONSTRAINT comment_threads_anchor_check,
    ADD CONSTRAINT comment_threads_anchor_check CHECK (anchor IN ('page', 'text', 'detached', 'placing')),
    ADD CONSTRAINT comment_threads_placing_check CHECK (anchor <> 'placing' OR (marked_seq IS NULL AND quote IS NULL)),
    -- Whatever has lost its words had them once.
    ADD CONSTRAINT comment_threads_detached_check CHECK (anchor <> 'detached' OR marked_seq IS NOT NULL);

-- Those that are not there are few, and whoever takes away the ones that nobody is making asks for them every
-- hour: without reading the threads that are there.
CREATE INDEX comment_threads_placing ON comment_threads (id) WHERE anchor = 'placing';

-- The mark of a thread that was deleted and is still on the words of its page. It is written with the delete
-- and goes when the mark is taken off, so that a server which stops in between, or a page that cannot be
-- written at that moment, delays it and never loses it. The page gone, there is nothing to take it off.
CREATE TABLE comment_marks_left (
    workspace_id UUID NOT NULL,
    page_id UUID NOT NULL,
    thread_id UUID NOT NULL,   -- of no row: the thread is gone
    deleted_by UUID NOT NULL,  -- no foreign key
    since TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, page_id, thread_id),
    CONSTRAINT comment_marks_left_page_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES pages ON DELETE CASCADE
);
