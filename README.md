# WorkoutProgrammer
A rewrite of the workoutroutinegenerator as an application

It creates a training program from a list of weeks and a list of exercises. You choose the intensity and volume of each week, the days for each exercise, and the top set for each of those days. Every week has the same exercises on the same days. A program can also start with one week that you repeat for as long as it works, with [emerging strategies](#emerging-strategies). Sets, reps and percentages follow from these, within the suggested reps for each exercise.

## Run it
With [Rust](https://rustup.rs) installed:

```
cargo run
```

Then open http://localhost:3000. Set the `PORT` environment variable to use another port.

The exercise list, saved programs, logged sets, cardio sessions, 1RMs and settings are kept in a SQLite file, `workouts.db`, created in the current folder on the first run. Set `DATABASE_PATH` to keep it elsewhere.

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
| Light+ | 3–6 | 18–30 | 6 × 3 at 68% | 6 × 4 at 66% | 6 × 5 at 64% |
| Light | 3–6 | 18–30 | 6 × 3 at 65% | 6 × 4 at 63% | 6 × 5 at 61% |

The ranges and curves are the project owner's. How the total is split is this project's choice: sets are as short as the range allows, and get longer when that would take more than 6 sets. The total can be a few reps off when it doesn't divide evenly, but never goes over the maximum.

Known limits:

- **The curves are only used up to 12 reps per set.** All of them except Max are fitted to a chart that covers 1 to 10 reps, and drop too fast past that. At 20 reps, Light and Moderate are below zero.
- **Not every pairing makes sense.** Max with high volume, for example, isn't meant to be planned. The page still offers every pairing for now.
- **Totals are for one exercise in one workout.** Nothing limits the total work across a workout or week.

## Suggested reps
Each exercise in the list has a goal, which sets its suggested reps per set unless the exercise has its own:

| Goal | Reps per set | Examples |
|---|---|---|
| Competition | 1–3 | Snatch, clean, clean and jerk |
| Max power | 1–5 | Snatch pull, clean pull, push press |
| General strength | 1–12 | Squats, bench press, strict press, deadlifts |
| Bodybuilding | 8–20 | Curl, leg press, lateral raise |

The ranges are coaching defaults, not limits set by research. General strength exercises can't go above 12. Muscle grows similarly [across a wide range of loads](https://pmc.ncbi.nlm.nih.gov/articles/PMC7927075/) when sets are hard enough, so 8–20 is a practical choice.

They combine with the intensity like this:

- **The ranges overlap:** both ranges limit the reps in each set, and the curve gives the percentage for those reps. A light, high-volume week is 6 × 5 at 61%, so an exercise added with 1–3 reps gets 10 × 3 at 65%, unless it is a competition lift. No exercise gets more than 10 sets.
- **Competition lifts get fewer sets at Moderate+ or lighter:** 4, 5 or 6 for low, medium and high volume, usually of 3 reps. A light, high-volume week is 6 × 3 at 65% for a snatch. Light weeks are for building a base or for recovery, and triples at these weights aren't a way to build muscle, so the total reps can be below the intensity's minimum. They never go over its maximum. The set counts are this project's choice. Heavier weeks follow the total reps as usual.
- **The exercise needs more reps than the intensity allows:** as for all bodybuilding exercises, volume picks 2, 3 or 4 sets, and there is no exact rep count or percentage. Any reps in the suggested range will do, with a weight that leaves 1–3 in reserve.
- **The exercise allows 10 or more reps, in a high-volume week at Moderate+ or lighter:** general strength exercises get 4 sets of 8–12 the same way, because high volume at these intensities is for building muscle.
- **The exercise needs fewer reps than the intensity asks for:** it gets the top of its own range, at the percentage for those reps.
- **The exercise isn't in the list:** only the intensity limits the reps.

### Choosing the reps yourself
An exercise can have chosen reps, to get an exact count and a percentage in any week. They must be within its suggested reps and at most 12. Volume still sets the total reps, or the sets for competition lifts at Moderate+ or lighter, and the curve gives the percentage. A squat with 8 reps in a heavy, medium-volume week is 2 × 8 at 71%.

- **Max weeks stay at singles.** That curve is close to the most a person can lift for each number of reps, which can't be repeated for several sets.
- **Long sets come out light.** At 12 reps, every other intensity except Heavy+ is below 60%. Loads above 60% [build more strength](https://pmc.ncbi.nlm.nih.gov/articles/PMC7927075/).

The percentages are of the exercise's own 1RM. Pulls are usually loaded from the snatch or clean 1RM instead, [often at 100% or more](https://dxpprod.nsca.com/globalassets/about/position-statements/weighlifting-for-sports-performance.pdf), which this project doesn't do yet.

## Top sets and backoff sets
An exercise can start with a top set, which is one heavy set of 1 to 5 reps. The rest of its sets are then backoff sets. Longer top sets are [volume top sets](#volume-top-sets-and-dropsets).

Each day of each exercise has its own top set, so squats can have a volume top set on Monday, a heavy single on Wednesday and none on Friday. The choices apply to every week of the program. A day can also leave the reps to auto, where each week's settings choose:

| Week | Top set | Guide weight |
|---|---|---|
| Heavy or Heavy+, at any volume | 1 rep | 93% |
| Moderate or Moderate+, high volume | 5 reps | 84% |
| Moderate or Moderate+, low or medium volume | 3 reps | 88% |
| Light or Light+ | None, so that the week stays easy | |
| Max | None, because every set is already a heavy single | |

Light and Max weeks have no top set even when an exercise's reps are chosen. Its sets are then the same as without one.

- **Every top set aims for RPE 8**, which means two reps left. The weight should be adjusted on the day to match that. The percentage is only a guide, and is the Max curve's value for two more reps than the set has.
- **Backoff sets are a percentage lighter than the top set**, so they follow what was actually lifted that day. The week sets the size of the drop: it is what takes the guide weight down to the week's usual percentage, and at least 5%. In a heavy, medium-volume week it is 10%, from 93% to 84%.
- **The top set's reps count toward the exercise's total**, so longer top sets leave fewer backoff sets, but always at least one. Instead of 5 × 3, a heavy, medium-volume week has 4 × 3 after a single, and 3 × 3 after a five.
- **Long backoff sets without an exact rep count** get a drop too, from the Max curve at the middle of their range with two reps left. For a squat after a top set of five, 8–12 reps start 12% lighter. The total counts them at the bottom of their range, so any top set replaces one of them. Sets averaging more than 10 reps get no drop.
- **Top sets stay within the exercise's suggested reps.** Bodybuilding exercises start at 8, so they need a volume top set of at least 8, and can't use auto. Exercises that stop at 5 reps or fewer, such as snatches, can't have a volume top set. The app says so instead of changing the choice.
- **The number of backoff sets can be chosen for each day**, from 1 to 10. The choice replaces the calculated number, and the total reps then no longer limit it.
- **The reps in each backoff set can be chosen for each day too**, within the exercise's suggested reps and at most 12. The week's curve gives the weight for those reps, so shorter sets are heavier. On auto, they are the exercise's chosen reps or, without those, up to the week.
- **The size of the drop can be chosen for each day**, from 0 to 50%. It then decides the weight instead of the week's curve, and doesn't change the reps or the number of sets. The app refuses a drop that leaves less than one rep in reserve in each backoff set, going by the Max curve, and says what the smallest one is. Five reps after a single need at least 7%. As many reps as the top set are always possible at the same weight. Tiredness from set to set isn't counted, so small drops with many sets can still be too hard.
- **Whether an exercise suits a top set is up to the user.** Snatches and cleans often fail on technique before strength runs out, which makes reps left hard to judge, but the app doesn't refuse them.

A small, exploratory [study of powerlifters](https://pmc.ncbi.nlm.nih.gov/articles/PMC8435792/) compared a single at RPE 9–9.5 alone with the same single followed by 2 × 3 at 80% of it. The group with backoff sets gained more. [Another study](https://openrepository.aut.ac.nz/bitstream/10292/12177/2/RPE%20volume%20autoregulation.pdf) used backoff sets 2–6% lighter than the top set. RPE 8, how the drop is chosen and how sets are counted are this project's choices.

### Different work on different days
Changing the work from day to day within a week is called daily undulating periodization. [A meta-analysis](https://pubmed.ncbi.nlm.nih.gov/35044672/) of studies with equal volume found that undulating programs raised the 1RM more than linear ones. The difference was only seen in trained people, where it was borderline (effect size 0.61, 95% confidence interval 0.00 to 1.22). Muscle growth was the same.

The order of the days may matter too. In [a six-week study of 18 powerlifters](https://pubmed.ncbi.nlm.nih.gov/26332783/), hypertrophy, power, strength gave a larger bench press gain than hypertrophy, strength, power, but no clear difference in the squat or deadlift. The app doesn't suggest an order.

Only the top set and the sets after it differ between days here. The intensity and volume are still set for the whole week, so in light weeks every day is light and has no top set.

### Volume top sets and dropsets
An exercise can have a top set of 6 to 12 reps instead, for building muscle. Volume dropsets follow it, as in Cody Lefever's [General Gainz](https://swoleateveryheight.blogspot.com/2022/01/), where they are also called half-sets. They keep the top set's weight and drop its reps:

| Top set at RPE 9 | Guide weight for every set | Reps per dropset |
|---|---|---|
| 6 | 84% | 4 |
| 8 | 80% | 5 |
| 10 | 76% | 6 |
| 12 | 72% | 7 |

- **The top set is close to a rep max.** It aims for RPE 9, which is one rep left. The guide weight is the Max curve's value for one more rep than the set has.
- **Dropsets have 50–66% of the reps done in the top set**, depending on its RPE: half at RPE 10, about 58% at RPE 9, and two thirds at RPE 8 or less, in whole reps. The plan assumes RPE 9. Logging the top set gives the reps for what was actually done.
- **Volume sets the number of dropsets:** 4, 5 or 6 for low, medium and high, unless a number is chosen for the day. The week's intensity and its total reps don't change it.
- **That number is not a limit.** The page shows it with a plus, such as 4+. If more sets feel good, do them, and expect to go heavier soon. The app doesn't raise the weight by itself. The number done [can be logged](#logging-dropsets-and-backoff-sets).
- **They are only used when chosen.** Auto never gives one.
- **The exercise's chosen reps per set are ignored** where it has a volume top set. They still apply in light weeks.

General Gainz sets the method, but RPE 9, how the RPE picks the share, how the number of sets is chosen, and going past 10 reps are this project's choices. The guide weights are close to [pooled results from many studies](https://pmc.ncbi.nlm.nih.gov/articles/PMC10933212/), where people could do about 9 bench presses at 80% and 14 at 70%. The leg press allowed about 13 and 19, so how many reps a percentage allows depends on the exercise.

### Strength endurance
Any day of an exercise can have long sets for strength endurance instead of a top set. They have 15 reps up to the exercise's own maximum, or 20 if it isn't in the list, with a weight that leaves 1–3 in reserve. Volume picks 2, 3 or 4 sets. The week's intensity and the exercise's chosen reps don't change them.

Only exercises suggested for 15 reps or more can have them, so mostly bodybuilding ones. Competition and max power lifts are left out because technique would limit such long sets, and squats because general strength exercises stop at 12 reps.

The evidence is weaker than for the other qualities:

- **At a percentage of the current 1RM**, sets of 15 reps or more [improved endurance more](https://researchers.westernsydney.edu.au/en/publications/influence-of-total-repetitions-per-set-on-local-muscular-enduranc/) than shorter ones. Compared with the 1RM from before the training, there was no difference.
- **At a fixed weight**, endurance [seems to follow maximal strength](https://www.jstage.jst.go.jp/article/trainology/9/1/9_1/_article), so heavy training builds it too.

The number of sets, and when a set [counts](#what-a-program-covers), are this project's choices. The page can't choose these days, and drops them when it copies a program. The React app can.

## Emerging strategies
A program can follow [emerging strategies](https://download.styrke.dk/?file=S02.+RTS-seminar+december+2019++2.+Emerging+Strategies+Basics.pdf&page=traening) instead of weeks that are planned in advance. The method is Mike Tuchscherer's, of Reactive Training Systems:

1. **Repeat one week.** You choose one week, and do it again for as long as your lifts go up. The RPE sets the weight of the top sets, so it rises with your strength.
2. **Take easier weeks once progress stops.** They are usually called a pivot. They have the same exercises and days at Light intensity, no top sets, and at most half of the sets. A third of the block's length is suggested, as in the seminar linked above, and at least one week.
3. **Start a new block with a changed week.** You choose what changes, such as the volume, the intensity, the top sets or the exercises. The app doesn't suggest what, because logs can show that progress stopped but not why.

The app suggests the next step after the last workout of each week, but **you always decide**. Any week without logs can be taken back while it is the last one. The method is chosen when a program is created and can't change later. A new program with the other method can start from the settings of an old one.

The week needs an intensity from Moderate to Heavy+ and at least one top set, because the app follows the 1RMs estimated from top sets.

### How the 1RM is estimated
The RPE of a logged top set gives the reps that were left. The Max curve gives the percentage for all the reps that were possible. A single of 140 kg at RPE 8 could have been 3 reps, which is 93%, so the estimate is about 151 kg. This is the calculation behind the guide weights turned around, except that one rep at RPE 10 counts as 100%.

- **There is no estimate below RPE 7**, or for more than 15 possible reps. In [one study](https://www.frontiersin.org/journals/psychology/articles/10.3389/fpsyg.2020.565416/pdf), summarised in its introduction, people were off by about 2 reps with 1 left, 4 with 3 left, and 5 with 5 left.
- **A week's estimate combines its days.** Each day is only compared with the same day in other weeks, so a missed day doesn't look like a change in strength.
- **An exercise's current estimate** is the average of its latest top sets, up to 3, from the 4 weeks before the newest. It never replaces a [1RM you entered](#your-1rms).

### When progress has stopped
A lift has stalled when the average of its last two weeks is no better than that of two weeks in a row before them. It needs 5 logged weeks in the block first. An easier week is suggested when more lifts have stalled than still go up.

Waiting this long is on purpose. Even tested 1RMs vary by [about 2.5%](https://openrepository.aut.ac.nz/bitstreams/890943e2-ab7d-4276-9abe-b1ed85c6a02d/download) to [4.2%](https://pubmed.ncbi.nlm.nih.gov/32681399/) from one time to the next. That is as much as a few weeks of progress. Some rules were compared in a simulation of a lift that gains 1% a week and peaks in week 6:

| Rule | Stops too early, estimates vary by 1.7% | Stops too early, estimates vary by 3% | Weeks too late on average |
|---|---|---|---|
| No new best for 2 weeks | 36% | 55% | 0.7–1.5 |
| No new best for 3 weeks | 9% | 20% | 2.6–3.7 |
| This app's rule | 12% | 29% | 1.2–2.1 |

Known limits:

- **The method itself is barely tested.** No controlled trial of emerging strategies was found in a quick search. It comes from coaching practice.
- **Easier weeks are for recovery, not a proven way to get stronger.** In [a trial with 39 trained people](https://pmc.ncbi.nlm.nih.gov/articles/PMC10809978/), a week off halfway through 9 weeks probably cost a little strength, and made no difference to muscle growth. That was a full week off, and not after a stall.
- **A slow lift can look stalled.** In the simulation, a lift that gains only 0.5% a week is stopped too early 33–45% of the time.
- **Weeks count by their number, not their date.** A break between two weeks isn't noticed.
- **The app doesn't learn your time to peak yet.** That needs several finished blocks.

## Mobility
A program can have mobility drills after the exercises of chosen workouts. They are planned by position, which is a joint moving in one direction, because a muscle alone doesn't say what to train. This is only in the API, not on the page. The [React app](https://github.com/WorkoutRoutineOrganization/WorkoutProgrammerFrontend) uses it.

| Position | Muscles | Assisted | Bodyweight | Loaded |
|---|---|---|---|---|
| Ankles | Calves | Knee-to-wall lunge, holding a rack | Knee-to-wall lunge | Weighted knee-to-wall lunge |
| Deep squat | Glutes, adductors | Squat hold, holding a rack | Squat hold | Goblet squat hold |
| Hips apart | Adductors | Side lunge, hands on a bench | Cossack squat hold | Goblet Cossack squat, slow |
| Front of the hips | Quads | Half-kneeling stretch, holding a bench | The same, back foot on a bench | Split squat, back foot on a bench, slow |
| Hamstrings | Hamstrings | Lying leg raise with a strap | Standing forward fold | Straight-leg deadlift, slow |
| Overhead | Lats, chest | Bar hang, feet on the floor | Dead hang | Light pullover, slow |

- **Holds are 2 × 60 seconds and slow drills 3 × 8 reps of about 4 seconds.** Drills that work one side at a time have this for each side. The week's intensity and volume don't change it, and easier weeks keep it.
- **They come after the exercises**, and only on days that have some. More than 60 seconds of static stretching for a muscle right before lifting cost [about 4 to 7.5%](https://pmc.ncbi.nlm.nih.gov/articles/PMC6895680/) of strength and power.
- **They are counted in minutes for each position and muscle, never as sets.** Only one side counts.
- **A finished drill gets one log**, with the number of sets, and the weight if it is loaded. It doesn't count toward finishing a week in emerging strategies, or toward any 1RM.

Known limits:

- **You may not need it.** Strength training improves range of motion [about as much as stretching](https://pmc.ncbi.nlm.nih.gov/articles/PMC9935664). Lifts that already train a position aren't counted yet.
- **Loaded isn't proven to add more range.** In [an 8-week trial](https://pmc.ncbi.nlm.nih.gov/articles/PMC11212372/) of 18 people, slow straight-leg deadlifts and static stretching gained about the same. Only the deadlifts clearly added strength.
- **The dose is a compromise.** In [a review of 189 studies](https://fisiologiadelejercicio.com/wp-content/uploads/2024/12/Optimising-the-Dose-of-Static-Stretching-to-Improve-Flexibility.pdf), gains leveled off at about 10 minutes a week for a muscle. Three days of holds give 6. [Another review](https://pmc.ncbi.nlm.nih.gov/articles/PMC10980866) found no link with the total time.
- **The drills and their order are a coaching convention.** The app doesn't suggest when to go on to the next one yet.

## Saved programs
A program is saved under a name, and saved programs can be opened again from the page. There are no accounts, so everyone using the same database sees the same programs. Two programs can't have the same name. An open program can be renamed or deleted, and deleting can't be undone. Its logged sets are kept.

Both the settings and the resulting sets, reps and percentages are saved. A saved program therefore stays as it was, apart from weeks added to emerging strategies, when the exercise list or the way work is chosen changes. Creating it again from its settings uses the current rules.

Older programs were saved with one top set for all of an exercise's days, and the form gives it to each day. The oldest have top set reps for each week. When every week has the same, the form uses them for each day. Otherwise it sets those top sets to auto and says so.

## Logging top sets
In a saved program, each top set can be logged with its date, weight in kg, reps done and RPE. RPE can be in half steps. Logging the same top set again replaces its earlier log.

Logs belong to the exercise as well as the program. "Logged top sets" on the page shows an exercise's history across all programs, so it can be followed over time. Renaming a program keeps its logs, and so does deleting it. A single log can be deleted from the history. Like programs, logs are shared by everyone using the same database.

Known limits:

- **RPE is an estimate.** In one study, summarised [here](https://frontiersin.org/articles/10.3389/fpsyg.2020.565416/full), people had about 2 more reps left than they thought when they called 1 left, and about 5 more when they called 5. Those were long sets, and guesses tend to be better with heavier loads. A 1RM worked out from one log will be rough, and hard sets will say more than easy ones.
- **Exercises are matched by name.** "Back squat" and "Squat" have separate histories.
- **Only completed reps can be logged**, so a failed single can't be.

### Logging dropsets and backoff sets
After a volume top set is logged, the number of dropsets done can be logged with it. After a heavy one, the same goes for its backoff sets. It is one number, which can go above or below the plan and be corrected at any time. Their weight and reps follow from the top set and the plan, so they aren't asked for. This is only in the API for now, not on the page.

- **The planned number is kept with the log**, even if the program is deleted, so that the two can be compared.
- **Not logged is different from none.** The number is empty until it is logged, and the app never assumes that the planned sets were done.
- **Correcting the top set keeps the number.** Deleting its log deletes both.
- **Backoff sets say less than dropsets.** Dropsets follow from the logged top set alone, but the reps and weight of backoff sets are only in the program. They are gone once it is deleted, and where the plan says 8–12 reps, the log doesn't tell how many were done.

## Logging regular sets
An exercise without a top set gets one log for all its sets in a workout, to keep phone time during training short. This also covers every exercise in Light, Light+ and Max weeks. The log has the date, the weight in kg, the number of sets done and the reps in each set. The last set's RPE and reps are optional. This is only in the API for now, not on the page.

Like top set logs, these replace an earlier log of the same exercise in the same workout, belong to the exercise as well as the program, and stay when the program is deleted. The planned number of sets is kept with them.

Known limits:

- **Reps that fall from set to set are only partly visible.** After 10, 9 and 7 reps, the log can say 10 with 7 in the last set, but not the 9.
- **There is one weight for all sets.** Sets at other weights can't be told apart.
- **Bodyweight isn't included.** Pull-ups without added weight are logged at 0 kg, and assisted ones can't be logged properly.
- **Not logged is different from skipped.** An exercise that was skipped has no log, just like one that wasn't written down.

## Your 1RMs
A 1RM can be saved for each exercise, so that an app can show the plan's percentages in kg. This is only in the API, not on the page. The [React app](https://github.com/WorkoutRoutineOrganization/WorkoutProgrammerFrontend) uses it.

The user enters it. The API also gives [estimates from logged top sets](#how-the-1rm-is-estimated), but they never change it. Programs still store only percentages, so a new 1RM applies to every program at once. Saving one replaces the exercise's earlier one, without keeping a history.

Known limits:

- **A tested 1RM isn't exact.** In [a review of repeated tests](https://pubmed.ncbi.nlm.nih.gov/32681399/), results typically varied by 4.2% (the median coefficient of variation). The weights are a guide, and the RPE decides the real one for top sets.
- **Each exercise needs its own.** A front squat doesn't use the back squat's 1RM, and pulls don't use the snatch's or clean's.

## Cardio
Cardio sessions can be logged with their date, activity, minutes and effort. Distance and average heart rate are optional. This is only in the API, not on the page. The [React app](https://github.com/WorkoutRoutineOrganization/WorkoutProgrammerFrontend) uses it.

Effort is `easy` if the user could still talk, and `hard` if they could only say a few words at a time. Talking is [a valid guide to intensity](https://link.springer.com/article/10.1007/s40279-022-01690-3), and needs no heart rate monitor. RPE isn't used, because here it means reps left.

Sessions don't belong to a program, and don't change any sets, estimated 1RMs or what a program covers.

Known limits:

- **A session has one effort.** Intervals with easy breaks count as hard for all of their minutes, unless the parts are logged as separate sessions.
- **Sessions can't be changed**, only deleted and logged again.
- **Activities are matched by name.** "Running" and "Run" are different ones.

## The smallest weight step
The smallest step between two weights that can be loaded is saved as a setting: 0.5, 1, 1.25, 2, 2.5 or 5 kg. On a barbell it is twice the smallest plate, so 2.5 kg with 1.25 kg plates. An app rounds the weights it works out to the nearest step. Logged weights and 1RMs aren't rounded. It starts at 0.5 kg.

It is one setting for every exercise, so dumbbells or machines with other steps than the barbell need rounding by hand.

## Layout
- `crates/core`: the generator, with no web code
- `crates/api`: the HTTP API and the database, which also serves the page
- `crates/api/migrations`: the database tables and the starting exercise list
- `frontend`: the web page

## What a program covers
The API counts the weekly sets for each of 15 muscle groups, and what those sets train. A set counts fully for the muscles an exercise trains directly, and as half for those that only assist. Of the ways to count these, [this one fitted the research best](https://sportrxiv.org/index.php/server/preprint/view/460) for muscle growth and strength.

| Quality | A set counts when |
|---|---|
| Max strength | it has [1 to 5 reps at 80% of the 1RM or more](https://pmc.ncbi.nlm.nih.gov/articles/PMC7927075/) |
| Max power | the exercise's goal is competition or max power, at any weight |
| Hypertrophy | it has 5 reps or more, with at most 5 left, or it is a volume dropset |
| Strength endurance | it has 15 reps or more, with at most 5 left, and the exercise's goal isn't competition or max power |
| Other | it is none of these, such as 6 reps at 64% |

- **One set can count twice.** A hard set of 5 at 84% trains both max strength and hypertrophy, and a hard set of 15 trains both hypertrophy and strength endurance.
- **Sets with a range of reps are planned at its lowest.** Ordinary sets of 8–20 count for strength endurance only once 15 or more reps are logged.
- **Competition and max power exercises count only for power.** Speed and technique limit them, so they load and tire the muscles less than the percentage says. They still build some strength and muscle, which this leaves out.
- **The limits are this project's simplification.** Training [closer to failure builds more muscle](https://sportrxiv.org/index.php/server/preprint/view/295), but gradually, and there is no exact point where a set starts to count.
- **Counting power sets for each muscle has no research behind it.** It shows where the work goes, not how much is enough.
- **Which muscles an exercise trains is mostly based on anatomy**, not on measured growth. Squats are an exception: they [grew the quads, glutes and adductors, but not the hamstrings](https://link.springer.com/doi/10.1007/s00421-019-04181-y).
- **Logs have no percentage**, so logged sets are taken to be as heavy as planned here. [How heavy each lift is](#how-heavy-each-lift-is) uses the logged weights instead.

## How heavy each lift is
Counting sets can't tell a week at 82% from one at 92%. For each lift and week, the API therefore also gives:

- **Average intensity:** the average percentage of the 1RM over all reps.
- **Reps at 80% or more, and at 90% or more.** Of the ways to train compared in [a review](https://link.springer.com/article/10.1007/s40279-024-02006-3), the heaviest loads were the most likely to give the largest strength gains. The 1RM tests resemble heavy training, which may explain part of that.
- **INOL**, the intensity number of lifts: the reps divided by 100 minus the percentage, added up over all sets. It combines volume and intensity in one number for each workout and week.

INOL is for comparing weeks of the same lift. Its author, Hristo Hristov, also gives [limits for one lift](https://www.elitefts.com/wp/wp-content/uploads/2022/03/Hristove-article.pdf): 0.4 to 1 in a workout is doable and 1 to 2 tough, and under 2 in a week is easy, 2 to 3 tough and 3 to 4 brutal. These are one coach's rules of thumb, not tested research, so the app doesn't judge weeks by them.

- **Sets without a percentage aren't included**, such as those of 8–12 reps with 1–3 left. Their reps aren't exact, and INOL underrates light sets close to failure. They are counted separately, because a week with many of them is harder than its INOL.
- **Logged sets use their weight and the 1RM you entered.** Without a 1RM, they have no percentage. Only the current 1RM is known, so changing it also changes the earlier weeks.
- **Weights are allowed to be rounded.** A logged weight counts as 80% when it is within half of [the smallest weight step](#the-smallest-weight-step) of it, or less than about one percentage point below it.
- **INOL never uses more than 98%.** It grows without limit toward 100%.
- **Backoff sets are taken to follow the plan**, with its reps and its drop from the logged top set, because only their number is logged.

## Review of a program's design
The API can review a program in writing: what fits its goal, what to question, and why. It works for saved programs and for ones that are still being made. This is only in the API, not on the page. The [React app](https://github.com/WorkoutRoutineOrganization/WorkoutProgrammerFrontend) uses it.

The goal is strength, hypertrophy or weightlifting. Without a choice, it is weightlifting if at least a third of the sets are of competition and max power lifts, and otherwise whichever of the other two gets more sets.

Each comment either `fits` or is a `question`, and says what it rests on: `studies`, `limited` evidence, or a `coach`'s rule of thumb or common practice.

| Checked for | What is checked | A question if | Rests on |
|---|---|---|---|
| Hypertrophy | Muscle-building sets per muscle in an average week | under 5 or over 20 | [Studies](https://sportrxiv.org/index.php/server/preprint/view/460): 4 is the fewest with a measurable effect, and each set adds the most from 5 to 10 |
| Hypertrophy | Slow lifts that count as "other" | more than half of a lift's sets do | [Studies](https://sportrxiv.org/index.php/server/preprint/view/295) |
| Strength | Sets of 1–5 reps at 80% or more for each general strength lift | fewer than half of the weeks have 3 | [Limited](https://pubmed.ncbi.nlm.nih.gov/34527944/) |
| Strength | Days per week for each general strength lift | only one | [Studies](https://sportrxiv.org/index.php/server/preprint/view/460) |
| Strength | Whether those lifts change between weeks or days | all stay the same for 4 weeks or more | [Studies](https://pubmed.ncbi.nlm.nih.gov/35044672/): 0.31 effect size on the 1RM, none shown on growth |
| Weightlifting | Competition lifts at 80% or more | none gets there | Coach: [Prilepin's chart](https://liftvault.com/resources/prilepins-table-inol/) |
| Weightlifting | Slow lifts for the quads, such as squats | there are none | [Limited](https://repository.essex.ac.uk/33841/1/Joffe_et_al.pdf): a strong link with the squat, which doesn't prove a cause |
| Strength, weightlifting | The order within a workout | a main lift comes after other work | [Studies](https://pubmed.ncbi.nlm.nih.gov/32077380/) |
| Every goal | Muscle-building sets for a muscle in one workout | over 11 | [Limited](https://sportrxiv.org/index.php/server/preprint/view/537) |
| Every goal | Days in a row with hard sets for a muscle | 3 or more | Coach, and [two](https://pubmed.ncbi.nlm.nih.gov/29967584/) small [studies](https://pubmed.ncbi.nlm.nih.gov/27682004/) found no harm in 3 |
| Every goal | INOL of a lift | over 4 in a week or 2 in a workout | Coach: [Hristov](https://www.elitefts.com/wp/wp-content/uploads/2022/03/Hristove-article.pdf) |
| Every goal | Weeks in a row without a light one | over 8 | Coach: [athletes do it](https://pmc.ncbi.nlm.nih.gov/articles/PMC10948666) every 5.6 weeks, give or take 2.3, but [a trial](https://pmc.ncbi.nlm.nih.gov/articles/PMC10809978/) found no gain from a week off |

- **Questions aren't errors.** A program can have good reasons for each of them, so the app changes nothing and doesn't stop anything.
- **There is no overall score.** It would hide trade-offs, and look more certain than the evidence is.
- **Light and Light+ weeks are left out**, apart from the last row, unless all weeks are light. For emerging strategies, only the last block is reviewed, and not for staying the same or lacking a light week, because that is the method.
- **The exact limits are this project's choice**, based on the sources. Most effects change gradually.

Known limits:

- **It only knows the plan.** Logs, experience, sleep, injuries and cardio aren't looked at.
- **Each exercise counts on its own.** Back squats on Monday and front squats on Thursday are two lifts on one day each.
- **Exercises that aren't in the list can't be reviewed.** They are named in the response.

## Plan against reality
For a saved program, the API compares the logs with the plan:

- **Sets done**, out of those planned up to the last workout with a log. Later workouts aren't due yet. Extra sets are counted separately, so they don't hide missing ones elsewhere.
- **RPE difference:** the logged RPE minus the target, on average. Top sets have an exact target. Sets that should leave 1–3 reps have a target of RPE 7 to 9, and only what is outside it counts. Other sets have no target RPE.

If the difference keeps rising while the weight follows the plan, that hints at fatigue or a 1RM that is set too high. This is a reading of how RPE works and not a tested rule.

### When the RPE is consistently off
A lift is consistently off target when its last three logged RPEs that have a target are all at least 1 too high, or all at least 1 too low. Smaller or single differences happen by chance: people expect [about 1 rep fewer](https://sportrxiv.org/index.php/server/preprint/view/67) than they can really do. The rule itself is this project's choice.

It can mean two things: the weight is wrong for the lifter, or the lifter's ratings are. The API also compares the weight and reps of the top sets with the plan, because someone who lifts more than planned should first follow the plan. It never changes a weight or a 1RM by itself.

To find out which one it is, an app can suggest an anchor set: guess the reps left, then do as many as possible and count. `is_fast` marks competition and max power lifts, where going to failure tests technique more than strength.

- **Whether anchor sets make ratings better isn't settled.** [Nine trained men](https://pubmed.ncbi.nlm.nih.gov/37436724/) who took a bench press set to failure in every session for six weeks didn't clearly improve. [Another small study](https://digitalcommons.wku.edu/ijesab/vol11/iss11/76) with nine men found that practice helped. An anchor set still shows how far off a rating is now.
- **A coach's opinion is only a second one.** [259 coaches](https://pmc.ncbi.nlm.nih.gov/articles/PMC9588140/) who watched videos of squats and curls were off by 1.2 reps on average near the end of a set, and by 4.8 early in it.
- **Bar speed isn't used.** In [a study of the squat](https://pmc.ncbi.nlm.nih.gov/articles/PMC10901726/), it predicted the reps left with an error under 2, but only with a profile for each person and a sensor on the bar. It did worst with the lightest weights, so it helps least in long sets.

Known limits:

- **Skipped and not written down look the same.** Sets without a log are given separately.
- **A lower weight hides fatigue.** Someone who takes weight off the bar to stay at RPE 8 has a difference of 0. The average intensity of the logged sets shows it instead.
- **RPE is an estimate**, and a difference of half a point in one workout means little.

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

Intensity is `light`, `light_plus`, `moderate`, `moderate_plus`, `heavy`, `heavy_plus` or `max`. Volume is `low`, `medium` or `high`. An exercise can also have its `reps` per set, and `top_sets` for the days that start with a top set:

```json
{
  "name": "Back squat",
  "days": ["monday", "wednesday", "friday"],
  "top_sets": {
    "monday": { "reps": 8, "backoff_sets": 4 },
    "wednesday": { "reps": 1 },
    "friday": { "reps": 5, "backoff_sets": 3, "backoff_reps": 5, "backoff_drop_percent": 5 }
  }
}
```

A top set's `reps` are from 1 to 12, and more than 5 gives a volume top set and dropsets. `backoff_sets`, from 1 to 10, is the number of backoff sets or dropsets. `backoff_reps`, from 1 to 12, is the reps in each backoff set. `backoff_drop_percent`, from 0 to 50, is how much lighter they are than the top set. Neither can be used with a volume top set. `endurance_days` lists the days with [strength endurance](#strength-endurance) sets, such as `["friday"]`. A day can't have both. What is left out of a top set is chosen by each week's settings, or for `backoff_reps` by the exercise's `reps` if it has them, so `{}` is a top set with everything on auto. A request that can't be used returns an `error` message.

Add `"method": "emerging_strategies"` for [emerging strategies](#emerging-strategies), with only the week to repeat in `weeks`. Its weeks in the response also have a `block`, with its `number` and the `phase`, which is `development` or `easier`. Without a `method`, all weeks are planned in advance.

Add `mobility` for [drills after the exercises](#mobility). `position` is `ankles`, `deep_squat`, `hips_apart`, `hips_front`, `hamstrings` or `overhead`, and can be used once. `step` is `assisted`, `bodyweight` or `loaded`. The `days` must have exercises.

```json
"mobility": [{ "position": "ankles", "step": "assisted", "days": ["monday", "friday"] }]
```

Workouts in the response then have their own `mobility`, a list of drills with a `name`, a `cue` that says how to do it, `sets`, `reps`, `seconds_per_set` and `per_side`. `reps` is `null` for a hold. `GET /api/mobility/drills` lists every position with its muscles and drills.

The response has the same `weeks` in the same order, each with its `workouts`. An exercise's `top_set` has its `reps`, `rpe`, `percent_of_one_rep_max` and `backoff_drop_percent`, or is `null`. The exercise's own `sets` are the backoff sets or dropsets, and don't include the top set. The number of dropsets is what to do at least. Each exercise in a workout has its `rep_range`, or `null` if it isn't in the list. `reps` and `percent_of_one_rep_max` are `null` when any reps in `flexible_reps` will do, with 1–3 in reserve. Strength endurance sets also have `"is_endurance": true`.

`GET /api/exercises?search=hang sn` returns up to 20 exercises where each word starts a word in the name. Leave out `search` for the start of the list.

`POST /api/exercises` adds an exercise. Goal is `competition`, `max_power`, `general_strength` or `bodybuilding`. `min_reps` and `max_reps` are optional. So are `direct_muscles` and `indirect_muscles`, lists of the muscles it trains and of those that only assist. They can be `front_delts`, `side_delts`, `rear_delts`, `chest`, `upper_back`, `lats`, `biceps`, `triceps`, `abs`, `lower_back`, `glutes`, `quads`, `hamstrings`, `adductors`, `calves`.

`PATCH /api/exercises` with a `name` and both lists replaces the muscles of an exercise.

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

`POST /api/programs/{id}/weeks` adds a week to a program that follows emerging strategies, and returns the whole program. `next` is `repeat`, `easier_week` or `new_block`, which also needs the `settings` of the new week. `after_week` is the number of weeks the program has now, so that a request sent twice adds only one.

```json
{ "after_week": 5, "next": "easier_week" }
```

`DELETE /api/programs/{id}/weeks/{week}` removes the last week if it has no logs. After a new block, the program's `settings` are those of the last block.

`GET /api/programs/{id}/progress` returns how it is going. `suggestion` is `finish_week`, `repeat`, `easier_week` or `new_block`. `block_weeks` and `easier_weeks` count the weeks so far, and `suggested_easier_weeks` is how many suit the block. Each of the `lifts` has its estimated 1RM for each of its `weeks`, and a `state`, which is `too_early`, `progressing`, `stalled` or `null`.

`PATCH /api/programs/{id}` with a new `name` renames a program, and `DELETE /api/programs/{id}` deletes it.

`POST /api/program/coverage` takes the same body as `POST /api/program` and returns what the program would train. `weeks` has a `total` and the `muscles` for each week, both with the number of `sets` and how many of them train `max_strength`, `max_power`, `hypertrophy`, `strength_endurance` or `other`. `not_counted` lists the exercises that have no muscles in the exercise list. `heaviness` has a list of lifts for each week:

```json
{
  "exercise": "Back squat",
  "reps": 28,
  "average_percent": 84.3,
  "reps_at_80": 28,
  "reps_at_90": 1,
  "inol": 1.83,
  "workouts": [{ "day": "monday", "inol": 0.89 }, { "day": "friday", "inol": 0.94 }],
  "sets_without_percent": 0,
  "sets_without_one_rep_max": 0
}
```

The numbers aren't rounded. `reps_at_80` includes `reps_at_90`. `average_percent` is `null` without reps. The last two count the sets that aren't included.

Each week also has its `mobility`, with the minutes for each of the `positions` and `muscles`.

`GET /api/programs/{id}/coverage` returns the same for a saved program, as `planned` and as `done`, which has only the logged sets.

`POST /api/program/review` takes the same body as `POST /api/program` and [reviews its design](#review-of-a-programs-design). `GET /api/programs/{id}/review` does the same for a saved program. Both take an optional `?goal=`, which is `strength`, `hypertrophy` or `weightlifting`.

```json
{
  "goal": "strength",
  "suggested_goal": "strength",
  "weeks": [1, 2],
  "comments": [
    {
      "topic": "order",
      "kind": "fits",
      "title": "The main lifts come first",
      "text": "Strength rises the most in the exercises at the start of a workout.",
      "basis": "studies",
      "sources": [{ "title": "Analysis of 11 studies on exercise order", "url": "https://pubmed.ncbi.nlm.nih.gov/32077380/" }]
    }
  ],
  "not_reviewed": [],
  "without_muscles": []
}
```

`weeks` are the ones that were reviewed. `not_reviewed` has the exercises that aren't in the exercise list, and `without_muscles` those in the list without muscles, which are missing from the numbers for muscles.

`GET /api/programs/{id}/adherence` [compares its logs with the plan](#plan-against-reality). `last_workout` has the `week` and `day` of the last one with a log, or is `null`. `weeks` goes up to that week, with a list of lifts for each:

```json
{
  "exercise": "Back squat",
  "planned_sets": 10,
  "sets_done": 9,
  "extra_sets": 0,
  "sets_not_logged": 0,
  "rpe_difference": 0.5,
  "rpe_count": 1
}
```

`rpe_difference` is the average of `rpe_count` logged RPEs, or `null` without any.

`off_target` lists the lifts that are [consistently off](#when-the-rpe-is-consistently-off). `work` is how the top sets compared with the plan: `less`, `as_planned`, `more`, or `null` if that isn't known, such as without a 1RM.

```json
{ "exercise": "Back squat", "rpe_difference": 1.2, "workouts": 3, "work": "as_planned", "is_fast": false }
```

`PUT /api/programs/{id}/top-sets` logs one of a saved program's top sets, or replaces its log. `week` counts from 1, and `performed_on` is the date where the user is.

```json
{
  "week": 1,
  "day": "monday",
  "exercise": "Back squat",
  "performed_on": "2026-12-21",
  "weight_kg": 142.5,
  "reps": 1,
  "rpe": 8.5
}
```

The response adds the `estimated_one_rep_max_kg`, which is `null` if the set was too easy or too long to tell, the `dropset_reps` to do after it if it was a volume top set, the log's `id`, and the `program_id` and `program_name`, which are `null` once the program is deleted. It also has the `planned_dropsets`, which is `null` if the program has none there, and the `dropsets_done`, which is `null` until logged. `planned_backoff_sets` and `backoff_sets_done` are the same for backoff sets. `GET /api/programs/{id}/top-sets` lists a program's logs.

`PATCH /api/top-sets/{id}` logs how many dropsets were done after a volume top set, from 0 to 100, and returns the whole log. Send the new total each time, not the change, so that a request sent twice doesn't count twice.

```json
{ "dropsets_done": 6 }
```

After a heavy top set, send `backoff_sets_done` instead. A request has one of the two.

`GET /api/top-sets?exercise=back squat` lists an exercise's logs from every program, newest first. `GET /api/top-sets/exercises` lists the names that have logs. `DELETE /api/top-sets/{id}` deletes one.

`PUT /api/programs/{id}/regular-sets` logs all sets of one of a saved program's exercises without a top set, or replaces their log. `last_set_reps` and `last_set_rpe` can be left out, which also clears them in an earlier log. `weight_kg` is 0 for bodyweight alone.

```json
{
  "week": 1,
  "day": "monday",
  "exercise": "Snatch",
  "performed_on": "2026-12-21",
  "weight_kg": 80,
  "sets_done": 6,
  "reps": 3,
  "last_set_reps": 2,
  "last_set_rpe": 9
}
```

The response adds the `planned_sets`, the log's `id`, and the `program_id` and `program_name`. `GET /api/programs/{id}/regular-sets` lists a program's logs, and `GET /api/regular-sets?exercise=snatch` lists an exercise's logs from every program, newest first. `DELETE /api/regular-sets/{id}` deletes one.

`PUT /api/programs/{id}/mobility` logs one of a saved program's mobility drills, or replaces its log. Loaded drills also need a `weight_kg`, and others can't have one.

```json
{ "week": 1, "day": "monday", "position": "ankles", "performed_on": "2026-12-21", "sets_done": 2 }
```

The response adds what was planned: the `step`, `name`, `planned_sets` and `seconds_per_set`. `GET /api/programs/{id}/mobility` lists a program's logs, and `GET /api/mobility?position=ankles` lists a position's logs from every program, newest first. `DELETE /api/mobility/{id}` deletes one.

`PUT /api/one-rep-maxes` saves an exercise's 1RM, or replaces it. The weight must be more than 0 and at most 1000 kg.

```json
{ "exercise": "Back squat", "weight_kg": 150 }
```

The response adds the `updated_at` time in UTC. `GET /api/one-rep-maxes` lists all of them by name, and `DELETE /api/one-rep-maxes?exercise=back squat` deletes one.

`GET /api/one-rep-maxes/estimates` lists the estimates from logged top sets, each with the number of `sets` it is the average of and the date of the newest, `performed_on`.

`GET /api/settings` returns the settings, and `PATCH /api/settings` changes them. `weight_increment_kg` must be 0.5, 1, 1.25, 2, 2.5 or 5.

```json
{ "weight_increment_kg": 2.5 }
```

`POST /api/cardio` logs a cardio session. `effort` is `easy` or `hard`. `minutes` are from 1 to 1440. `distance_km` and `average_heart_rate` can be left out.

```json
{
  "performed_on": "2026-12-21",
  "activity": "Rowing",
  "minutes": 30,
  "effort": "easy",
  "distance_km": 6.5,
  "average_heart_rate": 135
}
```

The response adds the session's `id`. `GET /api/cardio` lists all sessions, newest first, and `DELETE /api/cardio/{id}` deletes one.
