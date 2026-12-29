-- What a person has asked the assistant, and what it answered. A conversation belongs to one member of one
-- workspace and goes with their membership. No row here has the text of a page in it.
CREATE TABLE ai_conversations (
    workspace_id UUID NOT NULL,
    id UUID NOT NULL,
    user_id UUID NOT NULL,
    title TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- When its last question was asked: the order of the list.
    used_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, id),
    CONSTRAINT ai_conversations_title_check CHECK (title = btrim(title) AND char_length(title) BETWEEN 1 AND 200),
    CONSTRAINT ai_conversations_member_fkey FOREIGN KEY (workspace_id, user_id)
        REFERENCES memberships ON DELETE CASCADE
);
CREATE INDEX ai_conversations_user ON ai_conversations (user_id, workspace_id, used_at DESC);

-- One question with its answer. It is stored twice: when it begins, as `running`, and when it ends, with
-- everything else. A server that stops in between leaves it `running`, and the next one makes it `interrupted`.
CREATE TABLE ai_turns (
    workspace_id UUID NOT NULL,
    id UUID NOT NULL,
    conversation_id UUID NOT NULL,
    question TEXT NOT NULL,
    -- As the model wrote it, with marks such as [[s3]] for the pages it rests on.
    answer TEXT NOT NULL DEFAULT '',
    state TEXT NOT NULL DEFAULT 'running',
    failure TEXT,
    resets_at TIMESTAMPTZ,
    -- Somebody asked the same again, and this one counts no more.
    standing TEXT NOT NULL DEFAULT 'kept',
    -- Where the question went and under which agreement: only what went to the same address, under the
    -- agreement that still stands, is ever sent again. No foreign key: the connection may be gone.
    connection_id UUID NOT NULL,
    origin TEXT NOT NULL,
    agreed_at TIMESTAMPTZ NOT NULL,
    model TEXT NOT NULL,
    input_tokens BIGINT NOT NULL DEFAULT 0,
    cached_tokens BIGINT NOT NULL DEFAULT 0,
    output_tokens BIGINT NOT NULL DEFAULT 0,
    started_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    ended_at TIMESTAMPTZ,
    PRIMARY KEY (workspace_id, id),
    CONSTRAINT ai_turns_question_check CHECK (char_length(question) BETWEEN 1 AND 8000),
    CONSTRAINT ai_turns_answer_check CHECK (char_length(answer) <= 200000),
    CONSTRAINT ai_turns_state_check CHECK (state IN
        ('running', 'done', 'stopped', 'cut_off', 'declined', 'over_limit', 'failed', 'interrupted')),
    CONSTRAINT ai_turns_failure_check CHECK (failure IN
        ('not_reached', 'key_refused', 'no_credit', 'busy', 'model_unknown', 'too_long', 'bad_answer',
         'signed_out', 'switched_off', 'not_agreed', 'other')),
    CONSTRAINT ai_turns_why_check CHECK ((state = 'failed') = (failure IS NOT NULL)),
    CONSTRAINT ai_turns_resets_check CHECK ((state = 'over_limit') = (resets_at IS NOT NULL)),
    CONSTRAINT ai_turns_ended_check CHECK ((state = 'running') = (ended_at IS NULL)),
    CONSTRAINT ai_turns_standing_check CHECK (standing IN ('kept', 'replaced')),
    CONSTRAINT ai_turns_tokens_check CHECK (input_tokens >= 0 AND cached_tokens >= 0 AND output_tokens >= 0),
    CONSTRAINT ai_turns_conversation_fkey FOREIGN KEY (workspace_id, conversation_id)
        REFERENCES ai_conversations ON DELETE CASCADE,
    -- The turns of a conversation in their order, and what a row of `ai_sources` names its turn by: with its
    -- conversation, so that it cannot say another one.
    CONSTRAINT ai_turns_conversation_key UNIQUE (workspace_id, conversation_id, id)
);
-- One question at a time in a conversation.
CREATE UNIQUE INDEX ai_turns_one_running ON ai_turns (conversation_id) WHERE state = 'running';

-- The pages that a turn rests on: those of which the model was given something in it (a title, a snippet or the
-- text), and those that the earlier answers rest on which went to the model with it. A page has one number in a
-- conversation, which the answer names it by. No foreign key to the page: a turn rests on a page also when that
-- one is gone for good, and is not sent again then.
CREATE TABLE ai_sources (
    workspace_id UUID NOT NULL,
    conversation_id UUID NOT NULL,
    turn_id UUID NOT NULL,
    page_id UUID NOT NULL,
    number INTEGER NOT NULL,
    -- The model was given nothing of the page in this turn: an earlier answer that went along rests on it.
    from_before BOOLEAN NOT NULL DEFAULT FALSE,
    -- The page got its number in this turn, in which the model was first given something of it.
    numbered BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (workspace_id, turn_id, page_id),
    CONSTRAINT ai_sources_number_check CHECK (number > 0),
    CONSTRAINT ai_sources_numbered_check CHECK (NOT (numbered AND from_before)),
    CONSTRAINT ai_sources_turn_fkey FOREIGN KEY (workspace_id, conversation_id, turn_id)
        REFERENCES ai_turns (workspace_id, conversation_id, id) ON DELETE CASCADE
);
-- The numbers of a conversation: one row for a page, however many turns rest on it. The next question reads
-- these and no others while it holds the lock of the workspace.
CREATE UNIQUE INDEX ai_sources_numbers ON ai_sources (workspace_id, conversation_id, page_id)
    INCLUDE (number) WHERE numbered;

-- What the model looked up in a turn, in its order: the words of a search, the page it read. Never what it found.
CREATE TABLE ai_lookups (
    workspace_id UUID NOT NULL,
    turn_id UUID NOT NULL,
    -- Which one of the turn it was: the first is 1.
    step INTEGER NOT NULL,
    kind TEXT NOT NULL,
    words TEXT,
    page_id UUID,
    PRIMARY KEY (workspace_id, turn_id, step),
    CONSTRAINT ai_lookups_kind_check CHECK (kind IN ('search', 'page', 'spaces', 'tags', 'recent')),
    CONSTRAINT ai_lookups_words_check CHECK ((kind = 'search') = (words IS NOT NULL) AND char_length(words) <= 500),
    CONSTRAINT ai_lookups_page_check CHECK ((kind = 'page') = (page_id IS NOT NULL)),
    CONSTRAINT ai_lookups_turn_fkey FOREIGN KEY (workspace_id, turn_id) REFERENCES ai_turns ON DELETE CASCADE
);

-- How much an account has used of a connection in a workspace on one day of UTC. Numbers only. `counted` is what
-- the limits of the connection look at. It goes with the workspace and with the account, and not with the
-- membership: whoever leaves and comes back has the day that they had. No foreign key to the connection: what
-- was used was used.
CREATE TABLE ai_usage (
    workspace_id UUID NOT NULL,
    user_id UUID NOT NULL,
    connection_id UUID NOT NULL,
    day DATE NOT NULL,
    counted BIGINT NOT NULL DEFAULT 0,
    input_tokens BIGINT NOT NULL DEFAULT 0,
    cached_tokens BIGINT NOT NULL DEFAULT 0,
    output_tokens BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (workspace_id, user_id, connection_id, day),
    CONSTRAINT ai_usage_check CHECK (counted >= 0 AND input_tokens >= 0 AND cached_tokens >= 0 AND output_tokens >= 0),
    CONSTRAINT ai_usage_workspace_fkey FOREIGN KEY (workspace_id) REFERENCES workspaces ON DELETE CASCADE,
    CONSTRAINT ai_usage_user_fkey FOREIGN KEY (user_id) REFERENCES users ON DELETE CASCADE
);
CREATE INDEX ai_usage_day ON ai_usage (day);
-- The key begins with the workspace: this finds the rows of an account that goes.
CREATE INDEX ai_usage_user ON ai_usage (user_id);

ALTER TABLE done_changes
    DROP CONSTRAINT done_changes_made_kind_check,
    ADD CONSTRAINT done_changes_made_kind_check CHECK (made_kind IN (
        'page', 'copy', 'space', 'group', 'workspace', 'file', 'files', 'tag', 'import', 'invite', 'token',
        'public_link', 'ai_connection', 'thread', 'comment', 'ai_conversation'
    ));
