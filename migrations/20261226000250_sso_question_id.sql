-- The question before an account is connected gets a name that is not a secret. A browser holds the
-- secret of the newest one only, so a yes in an older tab has to say which question it answers.

DELETE FROM sso_pending_links; -- they live for 10 minutes
ALTER TABLE sso_pending_links ADD COLUMN id UUID NOT NULL;
