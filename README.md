# WorkoutProgrammer
A rewrite of the workoutroutinegenerator as an application

It creates a training program from a list of weeks and a list of exercises. You choose the intensity and volume of each week, and the days for each exercise. Every week has the same exercises on the same days. Sets, reps and percentages follow from these, within the suggested reps for each exercise.

## Run it
With [Rust](https://rustup.rs) installed:

```
cargo run
```

Then open http://localhost:3000. Set the `PORT` environment variable to use another port.

The exercise list and saved programs are kept in a SQLite file, `workouts.db`, created in the current folder on the first run. Set `DATABASE_PATH` to keep it elsewhere.

Run the tests with `cargo test --workspace`.

## How a week is chosen
Each week depends only on its own settings, so two weeks with the same intensity and volume are identical. A program can have up to 52 weeks.

Each intensity has a range of reps per set, a range of total reps, and a curve that gives the percentage for a number of reps per set. Volume picks the minimum, middle or maximum total reps. An exercise whose suggested reps allow it gets this work on each of its days:

| Intensity | Reps per set | Total reps | Low volume | Medium volume | High volume |
|---|---|---|---|---|---|
| Max | 1 | 4–10 | 4 × 1 at 98% | 7 × 1 at 98% | 10 × 1 at 98% |
| Heavy+ | 1–2 | 4–10 | 4 × 1 at 94% | 4 × 2 at 91% | 5 × 2 at 91% |
| Heavy | 2–4 | 10–20 | 5 × 2 at 86% | 5 × 3 at 84% | 5 × 4 at 81% |
| Moderate+ | 3–6 | 12–24 | 4 × 3 at 74% | 6 × 3 at 74% | 6 × 4 at 72% |
| Moderate | 3–6 | 12–24 | 4 × 3 at 70% | 6 × 3 at 70% | 6 × 4 at 68% |
| Light+ | 3–6 | 18–30 | 6 × 3 at 74% | 6 × 4 at 72% | 6 × 5 at 70% |
| Light | 3–6 | 18–30 | 6 × 3 at 65% | 6 × 4 at 63% | 6 × 5 at 61% |

The ranges and curves are the project owner's. How the total is split is this project's choice: sets are as short as the range allows, and get longer when that would take more than 6 sets. The total can be a few reps off when it doesn't divide evenly, but never goes over the maximum.

Known limits:

- **The curves are only used up to 6 reps per set.** Past about 10 reps all of them except Max drop too fast. At 20 reps, Light and Moderate are below zero.
- **Light+ is heavier than Moderate.** Its curve is nearly the same as the one for Moderate+.
- **Totals are for one exercise in one workout.** Nothing limits the total work across a workout or week.

## Suggested reps
Each exercise in the list has a goal, which sets its suggested reps per set unless the exercise has its own:

| Goal | Reps per set | Examples |
|---|---|---|
| Olympic lift | 1–3 | Snatch, clean, clean and jerk |
| Pull | 1–5 | Snatch pull, clean pull |
| Strength | 1–12 | Squats, presses, deadlift |
| Bodybuilding | 8–20 | Curl, leg press, lateral raise |

The ranges are coaching defaults, not limits set by research. Muscle grows similarly [across a wide range of loads](https://pmc.ncbi.nlm.nih.gov/articles/PMC7927075/) when sets are hard enough, so 8–20 is a practical choice.

They combine with the intensity like this:

- **The ranges overlap:** both ranges limit the reps in each set, and the curve gives the percentage for those reps. A light, high-volume week is 6 × 5 at 61%, so a snatch gets 10 × 3 at 65%. No exercise gets more than 10 sets.
- **The exercise needs more reps than the intensity allows:** as for all bodybuilding exercises, intensity picks the reps and volume picks the sets. Reps go from the top of the range in a light week to the bottom in a max week, with 2, 3 or 4 sets. There is no percentage. Pick a weight that leaves 1–3 reps in reserve.
- **The exercise needs fewer reps than the intensity asks for:** it gets the top of its own range, at the percentage for those reps.
- **The exercise isn't in the list:** only the intensity limits the reps.

A squat's 1–12 reps overlap with every intensity, so squats still stop at 6 reps per set.

The percentages are of the exercise's own 1RM. Pulls are usually loaded from the snatch or clean 1RM instead, [often at 100% or more](https://dxpprod.nsca.com/globalassets/about/position-statements/weighlifting-for-sports-performance.pdf), which this project doesn't do yet.

## Saved programs
A program is saved under a name, and saved programs can be opened again from the page. There are no accounts, so everyone using the same database sees the same programs. Two programs can't have the same name. An open program can be renamed or deleted, and deleting can't be undone.

Both the settings and the resulting sets, reps and percentages are saved. A saved program therefore stays as it was when the exercise list or the way work is chosen changes. Creating it again from its settings uses the current rules.

## Layout
- `crates/core`: the generator, with no web code
- `crates/api`: the HTTP API and the database, which also serves the page
- `crates/api/migrations`: the database tables and the starting exercise list
- `frontend`: the web page

## API
`POST /api/program`

```json
{
  "weeks": [
    { "intensity": "moderate", "volume": "high" },
    { "intensity": "heavy", "volume": "medium" }
  ],
  "exercises": [{ "name": "Snatch", "days": ["monday", "thursday"] }]
}
```

Intensity is `light`, `light_plus`, `moderate`, `moderate_plus`, `heavy`, `heavy_plus` or `max`. Volume is `low`, `medium` or `high`. A request that can't be used returns an `error` message.

The response has the same `weeks` in the same order, each with its `workouts`. Each exercise in a workout has its `rep_range`, or `null` if it isn't in the list. `percent_of_one_rep_max` is `null` when the exercise needs more reps than the intensity allows.

`GET /api/exercises?search=hang sn` returns up to 20 exercises where each word starts a word in the name. Leave out `search` for the start of the list.

`POST /api/exercises` adds an exercise. Goal is `olympic_lift`, `pull`, `strength` or `bodybuilding`. `min_reps` and `max_reps` are optional.

```json
{ "name": "Zottman curl", "goal": "bodybuilding", "min_reps": 10, "max_reps": 15 }
```

`POST /api/programs` saves a program. `settings` is the same as the body of `POST /api/program`.

```json
{
  "name": "Spring block",
  "settings": {
    "weeks": [{ "intensity": "heavy", "volume": "medium" }],
    "exercises": [{ "name": "Snatch", "days": ["monday"] }]
  }
}
```

The response has the program's `id`, `name`, `created_at` time in UTC, `settings`, and the generated `program`.

`GET /api/programs` lists the `id`, `name` and `created_at` of every saved program, newest first. `GET /api/programs/{id}` returns one in full.

`PATCH /api/programs/{id}` with a new `name` renames a program, and `DELETE /api/programs/{id}` deletes it.
