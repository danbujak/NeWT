-- 0022: income lines are kept in named sections, each covering a period within
-- one year (spec 036). `counted` says whether the Years table and charts add up
-- its lines. Lines from before have no section until NeWT opens the file, which
-- makes one per year.

CREATE TABLE income_sections (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    from_date  TEXT NOT NULL,
    to_date    TEXT NOT NULL,
    counted    INTEGER NOT NULL CHECK (counted IN (0, 1)),
    deleted_at TEXT
) STRICT;

ALTER TABLE income_lines
    ADD COLUMN section_id TEXT REFERENCES income_sections (id);
