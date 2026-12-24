-- These pulls are slow lifts, and push presses are fast ones. Each gets the
-- usual reps of its new goal.
UPDATE exercises SET goal = 'general_strength', min_reps = 1, max_reps = 12
WHERE lookup_name IN ('snatch deadlift', 'clean deadlift');

UPDATE exercises SET goal = 'max_power', min_reps = 1, max_reps = 5
WHERE lookup_name IN ('push press', 'snatch push press');
