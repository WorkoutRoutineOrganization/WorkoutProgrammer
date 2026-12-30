-- The settings of the later blocks of programs that follow emerging strategies. The
-- first block's are in programs, and so are the weeks of every block.
CREATE TABLE program_blocks (
    program_id INTEGER NOT NULL REFERENCES programs (id) ON DELETE CASCADE,
    -- Counted from 1, so the first one here is 2.
    number INTEGER NOT NULL,
    -- As JSON, like programs.settings.
    settings TEXT NOT NULL,
    PRIMARY KEY (program_id, number)
);
