# WorkoutProgrammer
A rewrite of the workoutroutinegenerator as an application

It creates a training program from a list of weeks and a list of exercises. You choose the intensity and volume of each week, and the days for each exercise. Every week has the same exercises on the same days. Sets, reps and percentages follow Prilepin's table, within the suggested reps for each exercise.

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

Intensity picks the row of [Prilepin's table](https://torokhtiy.com/blogs/guides/prilepins-chart), and volume picks the minimum, optimal or maximum total reps in that row. An exercise whose suggested reps allow it gets this work on each of its days:

| Intensity | % of 1RM | Low volume | Medium volume | High volume |
|---|---|---|---|---|
| Light | 60 | 6 × 3 | 6 × 4 | 6 × 5 |
| Moderate | 75 | 4 × 3 | 6 × 3 | 6 × 4 |
| Heavy | 85 | 5 × 2 | 5 × 3 | 10 × 2 |
| Max | 90 | 4 × 1 | 7 × 1 | 5 × 2 |

The table sets the total reps and the allowed reps per set. How they are split into sets is this project's choice.

The table comes from training records of the snatch and the clean and jerk, so using it for other exercises is [an extrapolation](https://catalystathletics.com/article/2229/Prilepins-Table-for-Olympic-Weightlifting/). It also covers one exercise in one workout, and doesn't limit the total work across a workout or week.

## Suggested reps
Each exercise in the list has a goal, which sets its suggested reps per set unless the exercise has its own:

| Goal | Reps per set | Examples |
|---|---|---|
| Olympic lift | 1–3 | Snatch, clean, clean and jerk |
| Pull | 1–5 | Snatch pull, clean pull |
| Strength | 1–12 | Squats, presses, deadlift |
| Bodybuilding | 8–20 | Curl, leg press, lateral raise |

The ranges are coaching defaults, not limits set by research. Muscle grows similarly [across a wide range of loads](https://pmc.ncbi.nlm.nih.gov/articles/PMC7927075/) when sets are hard enough, so 8–20 is a practical choice.

They combine with Prilepin's table like this:

- **The table fits:** the table sets the percentage and total reps, and the suggested reps limit each set. A light, high-volume week is 6 × 5 in the table, so a snatch gets 10 × 3. No exercise gets more than 10 sets.
- **The table doesn't fit:** when the lowest suggested reps are more than the table allows per set, as for all bodybuilding exercises, intensity picks the reps and volume picks the sets. Reps go from the top of the range in a light week to the bottom in a max week, with 2, 3 or 4 sets. There is no percentage. Pick a weight that leaves 1–3 reps in reserve.
- **The exercise isn't in the list:** the table is used as it is.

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

Intensity is `light`, `moderate`, `heavy` or `max`. Volume is `low`, `medium` or `high`. A request that can't be used returns an `error` message.

The response has the same `weeks` in the same order, each with its `workouts`. Each exercise in a workout has its `rep_range`, or `null` if it isn't in the list. `percent_of_one_rep_max` is `null` when the table doesn't fit.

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
