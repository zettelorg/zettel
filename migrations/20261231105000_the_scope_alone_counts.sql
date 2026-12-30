-- A program changes something with one call, and what it may change is its scope, whichever way it comes.
--
-- Lines about a program that only asked what a change would do. Nobody was shown them, and nothing writes such a line
-- any more.
DELETE FROM token_activity WHERE outcome = 'asked';

-- Whether AI clients may write with a token for the whole workspace. Its scope says that now. The constraint
-- names the scope and the space as well, so it does not go with the column by itself.
ALTER TABLE api_tokens
    DROP CONSTRAINT api_tokens_mcp_check,
    DROP COLUMN mcp_writes_everywhere;
