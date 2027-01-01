-- Search by meaning with a model that an admin of the server has chosen, over one of the connections of the assistant, in the
-- place of the one that comes with the server. Without a row for 'now' it is that one.
CREATE TABLE meaning_models (
    -- 'before': the model whose numbers go on answering until the one of 'now' has read all pages of a workspace.
    role TEXT PRIMARY KEY,
    -- NULL: the model that comes with the server, which is only ever the one before.
    connection_id UUID REFERENCES ai_connections ON DELETE CASCADE,
    model TEXT,
    -- Stands for this model as it was when it was tried. Numbers of another one are never compared with its own.
    series UUID,
    numbers INTEGER,
    sends_numbers BOOLEAN, -- whether it is asked for so many, or gives them by itself
    before_question TEXT,
    before_page TEXT,
    longest INTEGER, -- in characters. NULL: it reads every piece whole
    least REAL, -- the least cosine of a page that is near, which was found out for this model
    sample BYTEA, -- what it made of a fixed text, to notice another model under the same name
    english_alone BOOLEAN,
    chosen_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT meaning_models_role_check CHECK (role IN ('now', 'before')),
    CONSTRAINT meaning_models_built_in_check CHECK (
        CASE WHEN connection_id IS NULL THEN role = 'before' AND num_nonnulls(model, series, numbers, least, sample) = 0
             ELSE num_nulls(model, series, numbers, sends_numbers, before_question, before_page, least, sample, english_alone) = 0 END),
    CONSTRAINT meaning_models_model_check CHECK (char_length(model) BETWEEN 1 AND 200),
    CONSTRAINT meaning_models_numbers_check CHECK (numbers BETWEEN 32 AND 4096),
    CONSTRAINT meaning_models_prefix_check CHECK (char_length(before_question) <= 500 AND char_length(before_page) <= 500),
    CONSTRAINT meaning_models_longest_check CHECK (longest BETWEEN 1 AND 100000),
    CONSTRAINT meaning_models_least_check CHECK (least BETWEEN -1 AND 1),
    CONSTRAINT meaning_models_sample_check CHECK (octet_length(sample) BETWEEN 1 AND 5000)
);
CREATE INDEX meaning_models_connection ON meaning_models (connection_id);

-- While a model is exchanged for another one, a page has the numbers of both.
ALTER TABLE page_meaning DROP CONSTRAINT page_meaning_pkey, ADD PRIMARY KEY (workspace_id, page_id, made_by);
