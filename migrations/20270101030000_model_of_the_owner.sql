-- Search by meaning with a model that an admin of the server has chosen, over one of the connections of the assistant, in the
-- place of the one that comes with the server. The one that was chosen last reads the pages. Those before it are there as long as
-- they answer in some workspace that it has not read to its end. Without a row it is the one that comes with the server.
CREATE TABLE meaning_models (
    -- Stands for this model as it was when it was tried. Numbers of another one are never compared with its own. The model that
    -- comes with the server is the one without a connection, and has a fixed one.
    series UUID PRIMARY KEY,
    chosen BIGINT GENERATED ALWAYS AS IDENTITY UNIQUE,
    connection_id UUID REFERENCES ai_connections ON DELETE CASCADE,
    model TEXT,
    numbers INTEGER,
    sends_numbers BOOLEAN, -- whether it is asked for so many, or gives them by itself
    before_question TEXT,
    before_page TEXT,
    longest INTEGER, -- as pages are cut: a letter of most alphabets is one, anything else two. NULL: it reads every piece whole
    least REAL, -- the least cosine of a page that is near, which was found out for this model
    sample BYTEA, -- what it made of a fixed text, to notice another model under the same name
    english_alone BOOLEAN,
    CONSTRAINT meaning_models_built_in_check CHECK (
        CASE WHEN connection_id IS NULL THEN num_nonnulls(model, numbers, least, sample) = 0
             ELSE num_nulls(model, numbers, sends_numbers, before_question, before_page, least, sample, english_alone) = 0 END),
    CONSTRAINT meaning_models_model_check CHECK (char_length(model) BETWEEN 1 AND 200),
    CONSTRAINT meaning_models_numbers_check CHECK (numbers BETWEEN 32 AND 4096),
    CONSTRAINT meaning_models_prefix_check CHECK (char_length(before_question) <= 500 AND char_length(before_page) <= 500),
    CONSTRAINT meaning_models_longest_check CHECK (longest BETWEEN 1 AND 100000),
    CONSTRAINT meaning_models_least_check CHECK (least BETWEEN -1 AND 1),
    CONSTRAINT meaning_models_sample_check CHECK (octet_length(sample) BETWEEN 1 AND 5000)
);
CREATE INDEX meaning_models_connection ON meaning_models (connection_id);

-- Which model has read all pages of a workspace at least once since it was chosen, and can answer there. What changes later is
-- read later. Without this nobody could tell a model that is done from one that has begun.
CREATE TABLE meaning_done (
    workspace_id UUID NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    made_by BYTEA NOT NULL,
    PRIMARY KEY (workspace_id, made_by),
    CONSTRAINT meaning_done_made_by_check CHECK (octet_length(made_by) = 16)
);

-- While one model is exchanged for another one, a page has the numbers of both.
ALTER TABLE page_meaning DROP CONSTRAINT page_meaning_pkey, ADD PRIMARY KEY (workspace_id, page_id, made_by);
