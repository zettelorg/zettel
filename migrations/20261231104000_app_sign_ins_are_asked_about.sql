-- Somebody who signs in to the desktop app is asked about at the provider as everybody else is. It has said both of these
-- when the browser came back, and the app comes for its session some minutes later.
ALTER TABLE sso_app_sign_ins
    -- When they logged in there, if it says so. Nobody has proven that for this attempt, as `auth_time` is.
    ADD COLUMN logged_in_at TIMESTAMPTZ,
    ADD COLUMN refresh_sealed BYTEA; -- with ZETTEL_SECRET_KEY
