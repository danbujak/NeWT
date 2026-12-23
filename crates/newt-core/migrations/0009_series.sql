-- 0009: series typed by hand and plotted on the Projection chart (spec 033).
-- Values are exact decimal text, `USD n` when typed in USD (spec 032).

CREATE TABLE series (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    deleted_at TEXT
) STRICT;

CREATE TABLE series_points (
    id         TEXT PRIMARY KEY NOT NULL,
    series_id  TEXT NOT NULL REFERENCES series (id),
    date       TEXT NOT NULL,
    value      TEXT NOT NULL,
    deleted_at TEXT
) STRICT;

CREATE INDEX series_points_series ON series_points (series_id);
