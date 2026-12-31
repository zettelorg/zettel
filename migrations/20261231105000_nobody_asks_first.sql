-- A program changes something with one call, and what it may change is its scope, whichever way it comes.
--
-- Lines about a program that only asked what a change would do. Nobody was shown them, and nothing writes such a line
-- any more.
DELETE FROM token_activity WHERE outcome = 'asked';

-- `api_tokens.mcp_writes_everywhere` stays as it is. A token for the whole workspace that is made from now on has TRUE there
-- if its scope is more than `read`: the scope alone counts. One that has FALSE beside such a scope was made when its owner
-- was asked, and they did not agree. Over MCP it only reads, until it ends.
