-- Properties of pages, with one type so far, and imports.
--
-- Tags are the options of the property with the role 'tags', which each workspace gets when it is
-- first needed. Another type adds its columns to `property_values`, and a wider check on it.

CREATE TABLE properties (
    workspace_id UUID NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    id UUID NOT NULL,
    name TEXT NOT NULL,
    type TEXT NOT NULL CONSTRAINT properties_type_check CHECK (type IN ('multi_select')),
    role TEXT CONSTRAINT properties_role_check CHECK (role IN ('tags')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, id),
    CONSTRAINT properties_name_check CHECK (name = btrim(name) AND char_length(name) BETWEEN 1 AND 100)
);
CREATE UNIQUE INDEX properties_name_key ON properties (lower(name), workspace_id);
CREATE UNIQUE INDEX properties_role_key ON properties (role, workspace_id) WHERE role IS NOT NULL;

CREATE TABLE property_options (
    workspace_id UUID NOT NULL,
    property_id UUID NOT NULL,
    id UUID NOT NULL,
    name TEXT NOT NULL,
    color TEXT NOT NULL CONSTRAINT property_options_color_check
        CHECK (color IN ('grey', 'blue', 'green', 'amber', 'rose', 'violet')),
    position TEXT COLLATE "C" NOT NULL CONSTRAINT property_options_position_check CHECK (char_length(position) BETWEEN 2 AND 200),
    PRIMARY KEY (workspace_id, property_id, id),
    CONSTRAINT property_options_name_check CHECK (name = btrim(name) AND char_length(name) BETWEEN 1 AND 100),
    CONSTRAINT property_options_property_fkey FOREIGN KEY (workspace_id, property_id) REFERENCES properties ON DELETE CASCADE
);
CREATE UNIQUE INDEX property_options_name_key ON property_options (property_id, lower(name), workspace_id);

-- `slot` tells the values of one property apart: the option for a type that holds several, the nil
-- UUID for a type that holds one. So two people adding tags at once never collide.
CREATE TABLE property_values (
    workspace_id UUID NOT NULL,
    page_id UUID NOT NULL,
    property_id UUID NOT NULL,
    slot UUID NOT NULL,
    option_id UUID,
    PRIMARY KEY (workspace_id, page_id, property_id, slot),
    CONSTRAINT property_values_option_check CHECK (option_id IS NOT NULL AND slot = option_id),
    CONSTRAINT property_values_page_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES pages ON DELETE CASCADE,
    CONSTRAINT property_values_option_fkey FOREIGN KEY (workspace_id, property_id, option_id)
        REFERENCES property_options ON DELETE CASCADE
);
CREATE INDEX property_values_option ON property_values (option_id, page_id);

CREATE TABLE imports (
    workspace_id UUID NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    id UUID NOT NULL,
    status TEXT NOT NULL CONSTRAINT imports_status_check
        CHECK (status IN ('uploading', 'analysing', 'ready', 'importing', 'done', 'failed', 'cancelled')),
    file_name TEXT NOT NULL CONSTRAINT imports_file_name_check CHECK (char_length(file_name) BETWEEN 1 AND 255),
    archive_id UUID, -- the ZIP as a blob; NULL once the import is over
    report JSONB, -- `ImportReport`, from the analysis on
    root_page_id UUID, -- the page everything was put under, from 'importing' on; it may be gone since
    -- What was chosen when it was started, from 'importing' on. A server that starts again goes on with it.
    choices JSONB,
    problem TEXT, -- `ImportProblem`, for 'failed'
    created_by UUID REFERENCES users ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    ready_at TIMESTAMPTZ, -- a report nobody acts on for 7 days is dropped
    finished_at TIMESTAMPTZ,
    PRIMARY KEY (workspace_id, id),
    CONSTRAINT imports_report_check CHECK (status IN ('uploading', 'analysing', 'failed', 'cancelled') OR report IS NOT NULL),
    CONSTRAINT imports_started_check CHECK (status NOT IN ('importing', 'done') OR (root_page_id IS NOT NULL AND choices IS NOT NULL)),
    CONSTRAINT imports_finished_check CHECK (status <> 'done' OR finished_at IS NOT NULL),
    CONSTRAINT imports_problem_check CHECK ((status = 'failed') = (problem IS NOT NULL)),
    CONSTRAINT imports_archive_fkey FOREIGN KEY (workspace_id, archive_id) REFERENCES blobs
);
CREATE INDEX imports_archive ON imports (archive_id) WHERE archive_id IS NOT NULL;
CREATE INDEX imports_created_by ON imports (created_by);
-- One running at a time per workspace, and one in preparation per person: a report that waits for a
-- decision blocks nobody else.
CREATE UNIQUE INDEX imports_one_running ON imports (workspace_id) WHERE status = 'importing';
CREATE UNIQUE INDEX imports_one_prepared ON imports (workspace_id, created_by) WHERE status IN ('uploading', 'analysing', 'ready');

CREATE TABLE import_items (
    workspace_id UUID NOT NULL,
    import_id UUID NOT NULL,
    ordinal INTEGER NOT NULL, -- parents before children, siblings in order
    source_id TEXT NOT NULL, -- the note's id in Trilium
    title TEXT NOT NULL,
    note_type TEXT NOT NULL, -- as Trilium calls it
    parent_ordinal INTEGER, -- NULL: directly under the import's root page
    state TEXT NOT NULL CONSTRAINT import_items_state_check
        CHECK (state IN ('pending', 'imported', 'existing', 'skipped', 'clone', 'failed')),
    skip_reason TEXT, -- `ImportSkip`, for 'skipped'
    clone_of INTEGER, -- a further placement of the note with this ordinal
    -- Chosen before any page is made, so that links can point at pages that are still to come. No
    -- foreign key for the same reason, and because the line stays when the page is deleted.
    page_id UUID,
    raw JSONB, -- the note as the export describes it, so that nothing has to be imported again for the rest
    PRIMARY KEY (workspace_id, import_id, ordinal),
    CONSTRAINT import_items_page_check CHECK ((state IN ('skipped', 'clone')) = (page_id IS NULL)),
    CONSTRAINT import_items_skip_check CHECK ((state = 'skipped') = (skip_reason IS NOT NULL)),
    CONSTRAINT import_items_clone_check CHECK ((state = 'clone') = (clone_of IS NOT NULL)),
    CONSTRAINT import_items_import_fkey FOREIGN KEY (workspace_id, import_id) REFERENCES imports ON DELETE CASCADE
);
CREATE INDEX import_items_source ON import_items (source_id) WHERE state = 'imported';
CREATE INDEX import_items_page ON import_items (page_id) WHERE state = 'imported';
