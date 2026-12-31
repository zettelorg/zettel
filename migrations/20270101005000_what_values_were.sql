-- What people and programs took off pages can be put back.

-- An option of a select that was deleted, and the pages that had it. It can be brought back for 30 days, as a property can.
-- Beside `property_options` and not in it, so that nothing which reads options or values has to leave these out.
CREATE TABLE deleted_options (
    workspace_id UUID NOT NULL, id UUID NOT NULL, property_id UUID NOT NULL,
    name TEXT NOT NULL CONSTRAINT deleted_options_name_check CHECK (char_length(name) BETWEEN 1 AND 100),
    color TEXT NOT NULL CONSTRAINT deleted_options_color_check
        CHECK (color IN ('grey', 'blue', 'green', 'amber', 'rose', 'violet')),
    deleted_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, id),
    CONSTRAINT deleted_options_property_fkey FOREIGN KEY (workspace_id, property_id) REFERENCES properties ON DELETE CASCADE
);
CREATE INDEX deleted_options_property ON deleted_options (property_id);
CREATE INDEX deleted_options_at ON deleted_options (deleted_at);
CREATE TABLE deleted_option_pages (
    workspace_id UUID NOT NULL, option_id UUID NOT NULL, page_id UUID NOT NULL,
    PRIMARY KEY (workspace_id, option_id, page_id),
    CONSTRAINT deleted_option_pages_option_fkey FOREIGN KEY (workspace_id, option_id) REFERENCES deleted_options ON DELETE CASCADE,
    CONSTRAINT deleted_option_pages_page_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES pages ON DELETE CASCADE
);
CREATE INDEX deleted_option_pages_page ON deleted_option_pages (page_id);

-- What somebody took out of a cell that they may not know of by themselves any more: a person, a page or a tag, or the nil
-- UUID for whatever else, of a property that the page is known to have by its value alone. An answer has told them so (`was`),
-- and they may put it back into the same cell. So may the person whose program has done it, and no other program of theirs.
CREATE TABLE taken_values (
    workspace_id UUID NOT NULL, page_id UUID NOT NULL, property_id UUID NOT NULL, user_id UUID NOT NULL,
    token_id UUID NOT NULL, -- the program, or the nil UUID for somebody at a browser. No foreign key: it may end
    slot UUID NOT NULL, -- no foreign key: it is one of three kinds
    taken_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, page_id, property_id, user_id, token_id, slot),
    CONSTRAINT taken_values_page_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES pages ON DELETE CASCADE,
    CONSTRAINT taken_values_property_fkey FOREIGN KEY (workspace_id, property_id) REFERENCES properties ON DELETE CASCADE,
    CONSTRAINT taken_values_member_fkey FOREIGN KEY (workspace_id, user_id) REFERENCES memberships ON DELETE CASCADE
);
CREATE INDEX taken_values_property ON taken_values (property_id);
CREATE INDEX taken_values_member ON taken_values (user_id);
CREATE INDEX taken_values_at ON taken_values (taken_at);

-- What a program changed about values, for the person whose token it was: each value as it was, and what the program made of
-- it, both in the words of a request (`SaidValue`). It goes with the page and with the property.
CREATE TABLE token_activity_values (
    workspace_id UUID NOT NULL, activity_id UUID NOT NULL, page_id UUID NOT NULL, property_id UUID NOT NULL,
    was JSONB NOT NULL, became JSONB NOT NULL,
    PRIMARY KEY (workspace_id, activity_id, page_id, property_id),
    CONSTRAINT token_activity_values_line_fkey FOREIGN KEY (workspace_id, activity_id) REFERENCES token_activity ON DELETE CASCADE,
    CONSTRAINT token_activity_values_page_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES pages ON DELETE CASCADE,
    CONSTRAINT token_activity_values_property_fkey FOREIGN KEY (workspace_id, property_id) REFERENCES properties ON DELETE CASCADE
);
CREATE INDEX token_activity_values_page ON token_activity_values (page_id);
CREATE INDEX token_activity_values_property ON token_activity_values (property_id);
