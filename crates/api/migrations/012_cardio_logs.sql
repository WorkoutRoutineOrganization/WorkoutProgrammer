-- Cardio sessions. They don't belong to a program, so that any session can be logged.
CREATE TABLE cardio_logs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    -- The date where the user was, such as 2026-12-24.
    performed_on TEXT NOT NULL,
    -- Any name, such as Running. The apps suggest some.
    activity TEXT NOT NULL,
    minutes INTEGER NOT NULL,
    effort TEXT NOT NULL CHECK (effort IN ('easy', 'hard')),
    -- NULL if not given.
    distance_km REAL,
    average_heart_rate INTEGER
);

CREATE INDEX cardio_logs_by_date ON cardio_logs (performed_on);
