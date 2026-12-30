-- The choices that apply everywhere in the app. There is only one row.
CREATE TABLE settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    -- The smallest step between two weights that the user can load.
    weight_increment_kg REAL NOT NULL DEFAULT 0.5
);

INSERT INTO settings (id) VALUES (1);
