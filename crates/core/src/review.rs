//! A written review of a program's design: what fits its goal, what to question, and why.
//!
//! Each comment says what it rests on, because much of the usual advice is a coach's rule
//! of thumb. There is no overall score, which would hide trade-offs and look more certain
//! than the evidence is. Questions aren't errors: a program can have good reasons.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::coverage::{Coverage, Muscle, Muscles, SetCounts, SetGroup, count};
use crate::goal::Goal;
use crate::heaviness::Heaviness;
use crate::program::Day;

/// Weekly muscle-building sets for a muscle. The fewest with a measurable effect are 4, and
/// each set adds the most from 5 to 10.
const MIN_GROWTH_SETS: f64 = 5.0;
const GOOD_GROWTH_SETS: f64 = 10.0;
/// From here on, a set adds little, and few studies went much higher.
const MANY_GROWTH_SETS: f64 = 20.0;

/// The most muscle-building sets for a muscle in one workout where more still showed.
const MAX_WORKOUT_GROWTH_SETS: f64 = 11.0;

/// The fewest weekly sets for max strength that help a lift.
const MIN_STRENGTH_SETS: f64 = 3.0;

/// The most of a lift in a week and in a workout, by Hristo Hristov's rules of thumb.
const MAX_WEEKLY_INOL: f64 = 4.0;
const MAX_WORKOUT_INOL: f64 = 2.0;

/// Days in a row of hard work for a muscle that are worth a question.
const DAYS_IN_A_ROW: usize = 3;

/// Most athletes take an easier week at least this often: 5.6 weeks on average, with a
/// standard deviation of 2.3.
const MAX_WEEKS_WITHOUT_REST: usize = 8;

/// The fewest weeks in which doing the same every time is worth a question.
const MIN_WEEKS_TO_VARY: usize = 4;

/// What a whole program is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgramGoal {
    /// Lifting more once in lifts such as squats and bench presses.
    Strength,
    /// Building muscle.
    Hypertrophy,
    /// The snatch, the clean and jerk, and other fast lifts.
    Weightlifting,
}

/// What to review. Its exercises are the same in every week, apart from their sets.
#[derive(Debug, Clone, Default)]
pub struct Design {
    pub weeks: Vec<DesignWeek>,
    /// Whether the weeks are repeated until progress stops, instead of planned in advance.
    pub is_emerging: bool,
}

#[derive(Debug, Clone)]
pub struct DesignWeek {
    /// Counted from 1.
    pub number: usize,
    /// Whether the week is meant to be light. These aren't reviewed if there are others.
    pub is_easy: bool,
    pub workouts: Vec<DesignWorkout>,
}

#[derive(Debug, Clone)]
pub struct DesignWorkout {
    pub day: Day,
    /// In the order they are done.
    pub lifts: Vec<Lift>,
}

#[derive(Debug, Clone)]
pub struct Lift {
    pub name: String,
    pub goal: Goal,
    pub muscles: Muscles,
    pub groups: Vec<SetGroup>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Review {
    pub goal: ProgramGoal,
    /// The goal that the exercises and sets suggest.
    pub suggested_goal: ProgramGoal,
    /// The numbers of the weeks that were reviewed. Light weeks are left out if there are
    /// others.
    pub weeks: Vec<usize>,
    pub comments: Vec<Comment>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Comment {
    pub topic: Topic,
    pub kind: CommentKind,
    pub title: String,
    pub text: String,
    pub basis: Basis,
    pub sources: Vec<Source>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CommentKind {
    Fits,
    Question,
}

/// How well a comment is supported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    Studies,
    /// Few or small studies, or ones that can't show a cause.
    Limited,
    /// A rule of thumb or common practice.
    Coach,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    GrowthSets,
    EasySets,
    WorkoutSets,
    HeavySets,
    Frequency,
    Variation,
    HeavyCompetitionLifts,
    LegStrength,
    Order,
    DaysInARow,
    Inol,
    EasierWeeks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Source {
    pub title: &'static str,
    pub url: &'static str,
}

const fn source(title: &'static str, url: &'static str) -> Source {
    Source { title, url }
}

const WEEKLY_SETS: Source = source(
    "Analysis of 67 studies on weekly sets and days (preprint)",
    "https://sportrxiv.org/index.php/server/preprint/view/460",
);
const WORKOUT_SETS: Source = source(
    "Analysis of sets per workout (preprint)",
    "https://sportrxiv.org/index.php/server/preprint/view/537",
);
const CLOSE_TO_FAILURE: Source = source(
    "Analysis of closeness to failure (preprint)",
    "https://sportrxiv.org/index.php/server/preprint/view/295",
);
const POWERLIFTERS: Source = source(
    "Studies of powerlifters and their coaches",
    "https://pubmed.ncbi.nlm.nih.gov/34527944/",
);
const PERIODIZATION: Source = source(
    "Analysis of studies with equal volume",
    "https://pubmed.ncbi.nlm.nih.gov/35044672/",
);
const PRILEPIN: Source = source(
    "Prilepin's chart",
    "https://liftvault.com/resources/prilepins-table-inol/",
);
const SQUATS: Source = source(
    "Analysis of strength tests and weightlifting",
    "https://repository.essex.ac.uk/33841/1/Joffe_et_al.pdf",
);
const ORDER: Source = source(
    "Analysis of 11 studies on exercise order",
    "https://pubmed.ncbi.nlm.nih.gov/32077380/",
);
const IN_A_ROW_12_WEEKS: Source = source(
    "12-week study of 30 men",
    "https://pubmed.ncbi.nlm.nih.gov/29967584/",
);
const IN_A_ROW_7_WEEKS: Source = source(
    "7-week study of 21 men",
    "https://pubmed.ncbi.nlm.nih.gov/27682004/",
);
const INOL: Source = source(
    "Hristo Hristov's article",
    "https://www.elitefts.com/wp/wp-content/uploads/2022/03/Hristove-article.pdf",
);
const DELOAD_SURVEY: Source = source(
    "Survey of 246 athletes",
    "https://pmc.ncbi.nlm.nih.gov/articles/PMC10948666",
);
const DELOAD_TRIAL: Source = source(
    "Trial of a week off",
    "https://pmc.ncbi.nlm.nih.gov/articles/PMC10809978/",
);

/// Reviews a program for `goal`, or for the one it seems to have.
pub fn review(design: &Design, goal: Option<ProgramGoal>) -> Review {
    let weeks = training_weeks(design);
    let suggested_goal = suggest_goal(&weeks);
    let goal = goal.unwrap_or(suggested_goal);
    let repeats = design.is_emerging || design.weeks.len() > 1;

    let mut comments = Vec::new();
    match goal {
        ProgramGoal::Hypertrophy => {
            comments.extend(growth_sets(&weeks));
            comments.extend(easy_sets(&weeks));
        }
        ProgramGoal::Strength => {
            comments.extend(heavy_sets(&weeks));
            comments.extend(frequency(&weeks));
            if !design.is_emerging {
                comments.extend(variation(&weeks));
            }
        }
        ProgramGoal::Weightlifting => {
            comments.extend(heavy_competition_lifts(&weeks));
            comments.extend(leg_strength(&weeks));
        }
    }
    comments.extend(order(&weeks, goal));
    comments.extend(workout_sets(&weeks));
    comments.extend(days_in_a_row(&weeks, repeats));
    comments.extend(inol(&weeks));
    if !design.is_emerging {
        comments.extend(easier_weeks(&design.weeks));
    }
    Review {
        goal,
        suggested_goal,
        weeks: weeks.iter().map(|week| week.number).collect(),
        comments,
    }
}

type Weeks<'a> = [&'a DesignWeek];

impl DesignWeek {
    fn lifts(&self) -> impl Iterator<Item = (Day, &Lift)> {
        let workouts = self.workouts.iter();
        workouts.flat_map(|workout| workout.lifts.iter().map(|lift| (workout.day, lift)))
    }

    fn lifts_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = (Day, &'a Lift)> {
        self.lifts().filter(move |(_, lift)| lift.name == name)
    }
}

impl Lift {
    /// The sum of a number over its sets, such as those that build muscle.
    fn sets(&self, number: impl Fn(&SetCounts) -> f64) -> f64 {
        let groups = self.groups.iter();
        groups.map(|&group| number(&count(self.goal, group))).sum()
    }

    fn is_fast(&self) -> bool {
        matches!(self.goal, Goal::Competition | Goal::MaxPower)
    }

    /// Only the sets with a percentage.
    fn heaviness(&self) -> Heaviness {
        let mut heaviness = Heaviness::default();
        for group in &self.groups {
            if let Some(percent) = group.percent_of_one_rep_max {
                heaviness.add(group.sets, group.reps, percent.into(), 0.0);
            }
        }
        heaviness
    }
}

/// The weeks that aren't light, or all of them if every week is.
fn training_weeks(design: &Design) -> Vec<&DesignWeek> {
    let hard: Vec<_> = design.weeks.iter().filter(|week| !week.is_easy).collect();
    if hard.is_empty() {
        design.weeks.iter().collect()
    } else {
        hard
    }
}

/// Weightlifting if at least a third of the sets are of fast lifts, and otherwise what most
/// of the sets train. Lighter sets with few reps count for strength.
fn suggest_goal(weeks: &Weeks) -> ProgramGoal {
    let lifts = || weeks.iter().flat_map(|week| week.lifts());
    let sum =
        |number: fn(&SetCounts) -> f64| -> f64 { lifts().map(|(_, lift)| lift.sets(number)).sum() };
    let power = sum(|sets| sets.max_power);
    if power > 0.0 && 3.0 * power >= sum(|sets| sets.sets) {
        ProgramGoal::Weightlifting
    } else if sum(|sets| sets.hypertrophy) > sum(|sets| sets.max_strength + sets.other) {
        ProgramGoal::Hypertrophy
    } else {
        ProgramGoal::Strength
    }
}

/// The names of the lifts that `is_wanted` picks, in the order they first appear.
fn names<'a>(weeks: &Weeks<'a>, is_wanted: impl Fn(&Lift) -> bool) -> Vec<&'a str> {
    let mut names = Vec::new();
    for (_, lift) in weeks.iter().flat_map(|week| week.lifts()) {
        if is_wanted(lift) && !names.contains(&lift.name.as_str()) {
            names.push(lift.name.as_str());
        }
    }
    names
}

fn strength_lifts<'a>(weeks: &Weeks<'a>) -> Vec<&'a str> {
    names(weeks, |lift| lift.goal == Goal::GeneralStrength)
}

/// The muscle-building sets for each muscle in an average week.
fn growth_sets(weeks: &Weeks) -> Vec<Comment> {
    let mut total = Coverage::default();
    for (_, lift) in weeks.iter().flat_map(|week| week.lifts()) {
        for &group in &lift.groups {
            total.add(lift.goal, &lift.muscles, group);
        }
    }
    let mut low = Vec::new();
    let mut some = Vec::new();
    let mut good = Vec::new();
    let mut many = Vec::new();
    for (muscle, counts) in total.muscles {
        let sets = counts.hypertrophy / weeks.len().max(1) as f64;
        let list = match sets {
            _ if sets < MIN_GROWTH_SETS => &mut low,
            _ if sets < GOOD_GROWTH_SETS => &mut some,
            _ if sets <= MANY_GROWTH_SETS => &mut good,
            _ => &mut many,
        };
        list.push(format!("{} ({})", muscle.name(), number(sets)));
    }

    let mut comments = Vec::new();
    let mut add = |muscles: Vec<String>, kind, title: &str, text: &str| {
        if !muscles.is_empty() {
            comments.push(Comment {
                topic: Topic::GrowthSets,
                kind,
                title: title.to_owned(),
                text: format!("Sets in an average week: {}. {text}", list(&muscles)),
                basis: Basis::Studies,
                sources: vec![WEEKLY_SETS],
            });
        }
    };
    add(
        good,
        CommentKind::Fits,
        "Plenty of sets to grow",
        "More sets build more muscle, but each one adds less than the one before. 10 to 20 a week is a solid amount.",
    );
    add(
        some,
        CommentKind::Fits,
        "Enough sets to grow, with room for more",
        "From 5 to 10 sets a week, each set adds the most. If one of these muscles is a priority, a few more would probably help.",
    );
    add(
        low,
        CommentKind::Question,
        "Few sets for some muscles",
        "About 4 sets a week are the fewest with a measurable effect. Is it fine if these muscles mostly stay as they are? If not, add an exercise or a day for them. Sets of competition and max power lifts aren't counted here, although they build some muscle too.",
    );
    add(
        many,
        CommentKind::Question,
        "Many sets for some muscles",
        "Above 20 sets a week, more may still help, but each set adds little, and few studies went beyond 25. Would some of this time and recovery do more for another muscle?",
    );
    comments
}

/// Slow lifts whose sets are mostly too easy to build much muscle.
fn easy_sets(weeks: &Weeks) -> Option<Comment> {
    let is_mostly_easy = |name: &&str| {
        let lifts = || weeks.iter().flat_map(|week| week.lifts_named(name));
        let sum = |number: fn(&SetCounts) -> f64| -> f64 {
            lifts().map(|(_, lift)| lift.sets(number)).sum()
        };
        2.0 * sum(|sets| sets.other) > sum(|sets| sets.sets)
    };
    let mut lifts = names(weeks, |lift| !lift.is_fast());
    lifts.retain(is_mostly_easy);
    if lifts.is_empty() {
        return None;
    }
    Some(Comment {
        topic: Topic::EasySets,
        kind: CommentKind::Question,
        title: format!("{} {} far from failure", list(&lifts), agree(&lifts, "stops", "stop")),
        text: "Most of these sets have fewer than 5 reps, or leave more than 5 in reserve, so they add little muscle. A volume topset or a high-volume week brings them closer to failure. They can still be useful for technique or strength. The exact limit is this app's simplification, because growth increases gradually.".to_owned(),
        basis: Basis::Studies,
        sources: vec![CLOSE_TO_FAILURE],
    })
}

/// Whether each strength lift gets enough sets for max strength in most weeks.
fn heavy_sets(weeks: &Weeks) -> Vec<Comment> {
    let mut fits = Vec::new();
    let mut low = Vec::new();
    for name in strength_lifts(weeks) {
        let heavy_weeks = weeks
            .iter()
            .filter(|week| {
                let lifts = week.lifts_named(name);
                let sets: f64 = lifts
                    .map(|(_, lift)| lift.sets(|sets| sets.max_strength))
                    .sum();
                sets >= MIN_STRENGTH_SETS
            })
            .count();
        let text = format!("{name} ({heavy_weeks} of {})", weeks.len());
        if 2 * heavy_weeks >= weeks.len() {
            fits.push(text);
        } else {
            low.push(text);
        }
    }
    let comment = |lifts: Vec<String>, kind, title: &str, text: &str| {
        (!lifts.is_empty()).then(|| Comment {
            topic: Topic::HeavySets,
            kind,
            title: title.to_owned(),
            text: format!(
                "Weeks with at least 3 sets of 1 to 5 reps at 80% or more: {}. {text}",
                list(&lifts)
            ),
            basis: Basis::Limited,
            sources: vec![POWERLIFTERS],
        })
    };
    [
        comment(
            fits,
            CommentKind::Fits,
            "Enough heavy sets to get stronger",
            "About 3 to 6 such sets a week were the least that still raised a powerlift.",
        ),
        comment(
            low,
            CommentKind::Question,
            "Few heavy sets for some lifts",
            "About 3 to 6 such sets a week were the least that still raised a powerlift. In a block that builds a base, or for a lift that only supports another, this can be on purpose. Otherwise, try a Heavy week or a heavy top set.",
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// How many days a week each strength lift is done.
fn frequency(weeks: &Weeks) -> Vec<Comment> {
    let Some(week) = weeks.first() else {
        return Vec::new();
    };
    let (once, more): (Vec<_>, Vec<_>) = strength_lifts(weeks)
        .into_iter()
        .partition(|name| week.lifts_named(name).count() < 2);
    let comment = |lifts: Vec<&str>, kind, title: String, text: &str| {
        (!lifts.is_empty()).then(|| Comment {
            topic: Topic::Frequency,
            kind,
            title,
            text: text.to_owned(),
            basis: Basis::Studies,
            sources: vec![WEEKLY_SETS],
        })
    };
    let fits = comment(
        more.clone(),
        CommentKind::Fits,
        format!("{} {} on two or more days", list(&more), are(&more)),
        "Strength rises more when a lift is trained on more days, and the step from one to two adds the most. Muscle growth hardly depends on it.",
    );
    let question = comment(
        once.clone(),
        CommentKind::Question,
        format!("{} {} on one day a week", list(&once), are(&once)),
        "Across studies, strength rose more with two days a week than with one. Could the same sets be split over two days? A close variation on another day may do the same job.",
    );
    [fits, question].into_iter().flatten().collect()
}

/// Whether the strength lifts change between weeks or days.
fn variation(weeks: &Weeks) -> Option<Comment> {
    let lifts = strength_lifts(weeks);
    let changes = |name: &&str| {
        let mut work = weeks
            .iter()
            .flat_map(|week| week.lifts_named(name))
            .map(|(_, lift)| &lift.groups);
        let first = work.next();
        work.any(|groups| Some(groups) != first)
    };
    let (kind, title, text) = if lifts.iter().any(changes) {
        (
            CommentKind::Fits,
            "The work changes between weeks or days",
            "With equal volume, programs that vary their sets, reps and weights raised the 1RM a little more than ones that don't. Muscle growth was about the same.",
        )
    } else if weeks.len() < MIN_WEEKS_TO_VARY || lifts.is_empty() {
        return None;
    } else {
        (
            CommentKind::Question,
            "Every week and day has the same work",
            "With equal volume, programs that vary their sets, reps and weights raised the 1RM a little more than ones that don't. Could some weeks be heavier, or a day have another top set? The weights on the bar should still go up as you get stronger.",
        )
    };
    Some(Comment {
        topic: Topic::Variation,
        kind,
        title: title.to_owned(),
        text: text.to_owned(),
        basis: Basis::Studies,
        sources: vec![PERIODIZATION],
    })
}

/// Whether any competition lift is done with heavy weights.
fn heavy_competition_lifts(weeks: &Weeks) -> Option<Comment> {
    if names(weeks, |lift| lift.goal == Goal::Competition).is_empty() {
        return None;
    }
    let heavy = names(weeks, |lift| {
        lift.goal == Goal::Competition && lift.heaviness().reps_at_80 > 0
    });
    let (kind, title, text) = if heavy.is_empty() {
        (
            CommentKind::Question,
            "No competition lift goes to 80% or more".to_owned(),
            "Prilepin's chart, a summary of what successful Soviet-era weightlifters did, has 10 to 20 reps for a lift in a workout at 80 to 89%. In a block for technique or a base, staying lighter can be on purpose. Otherwise, plan some Heavy weeks.",
        )
    } else {
        (
            CommentKind::Fits,
            format!(
                "{} {} to 80% or more",
                list(&heavy),
                agree(&heavy, "goes", "go")
            ),
            "Practice with heavy weights is specific to lifting a maximum. Prilepin's chart, a summary of what successful Soviet-era weightlifters did, has 10 to 20 reps for a lift in a workout at 80 to 89%. It wasn't tested against other amounts.",
        )
    };
    Some(Comment {
        topic: Topic::HeavyCompetitionLifts,
        kind,
        title,
        text: text.to_owned(),
        basis: Basis::Coach,
        sources: vec![PRILEPIN],
    })
}

/// Whether a weightlifting program also trains leg strength.
fn leg_strength(weeks: &Weeks) -> Option<Comment> {
    let lifts = names(weeks, |lift| {
        lift.goal == Goal::GeneralStrength && lift.muscles.direct.contains(&Muscle::Quads)
    });
    let (kind, title, text) = if lifts.is_empty() {
        (
            CommentKind::Question,
            "No squats or other slow leg lifts".to_owned(),
            "Among weightlifters, those with a bigger squat almost always snatch and clean and jerk more. That doesn't prove that squats cause it, but it makes them worth considering. Is your leg strength trained elsewhere?",
        )
    } else {
        (
            CommentKind::Fits,
            format!(
                "{} {} leg strength",
                list(&lifts),
                agree(&lifts, "builds", "build")
            ),
            "Among weightlifters, those with a bigger squat almost always snatch and clean and jerk more. That is a link, and doesn't prove that squats cause it.",
        )
    };
    Some(Comment {
        topic: Topic::LegStrength,
        kind,
        title,
        text: text.to_owned(),
        basis: Basis::Limited,
        sources: vec![SQUATS],
    })
}

/// Whether the lifts that matter most come first in their workouts. For muscle growth, the
/// order makes no clear difference.
fn order(weeks: &Weeks, goal: ProgramGoal) -> Option<Comment> {
    let is_main = |lift: &Lift| match goal {
        ProgramGoal::Strength => lift.goal == Goal::GeneralStrength,
        ProgramGoal::Weightlifting => lift.is_fast(),
        ProgramGoal::Hypertrophy => false,
    };
    let is_support = |lift: &Lift| match goal {
        ProgramGoal::Strength => lift.goal == Goal::Bodybuilding,
        _ => !lift.is_fast(),
    };
    let mut late = Vec::new();
    let mut is_mixed = false;
    for workout in &weeks.first()?.workouts {
        let Some(first) = workout.lifts.iter().position(is_support) else {
            continue;
        };
        is_mixed |= workout.lifts.iter().any(is_main);
        let after: Vec<_> = workout.lifts[first..]
            .iter()
            .filter(|lift| is_main(lift))
            .map(|lift| lift.name.as_str())
            .collect();
        if !after.is_empty() {
            let earlier = &workout.lifts[first].name;
            late.push(format!(
                "{} after {earlier} on {:?}",
                list(&after),
                workout.day
            ));
        }
    }
    if !is_mixed {
        return None;
    }
    let (kind, title, text) = if late.is_empty() {
        (
            CommentKind::Fits,
            "The main lifts come first",
            "Strength rises the most in the exercises at the start of a workout.".to_owned(),
        )
    } else {
        (
            CommentKind::Question,
            "Some main lifts come after other work",
            format!(
                "{}. Strength rises the most in the exercises at the start of a workout. Is the earlier exercise the bigger priority that day? If not, swap them.",
                capitalize(&late.join("; "))
            ),
        )
    };
    Some(Comment {
        topic: Topic::Order,
        kind,
        title: title.to_owned(),
        text,
        basis: Basis::Studies,
        sources: vec![ORDER],
    })
}

/// Muscles with more muscle-building sets in one workout than are known to help.
fn workout_sets(weeks: &Weeks) -> Option<Comment> {
    let mut most: BTreeMap<Muscle, (f64, Day)> = BTreeMap::new();
    for workout in weeks.iter().flat_map(|week| &week.workouts) {
        let mut coverage = Coverage::default();
        for lift in &workout.lifts {
            for &group in &lift.groups {
                coverage.add(lift.goal, &lift.muscles, group);
            }
        }
        for (muscle, counts) in coverage.muscles {
            let sets = counts.hypertrophy;
            if sets > MAX_WORKOUT_GROWTH_SETS
                && most.get(&muscle).is_none_or(|&(earlier, _)| sets > earlier)
            {
                most.insert(muscle, (sets, workout.day));
            }
        }
    }
    if most.is_empty() {
        return None;
    }
    let muscles: Vec<_> = most
        .iter()
        .map(|(muscle, (sets, day))| format!("{} ({} on {day:?})", muscle.name(), number(*sets)))
        .collect();
    Some(Comment {
        topic: Topic::WorkoutSets,
        kind: CommentKind::Question,
        title: "Many sets for a muscle in one workout".to_owned(),
        text: format!(
            "Muscle-building sets: {}. Above about 11 in one workout, more sets didn't clearly build more muscle, but few studies went that high. Could some of them move to another day?",
            list(&muscles)
        ),
        basis: Basis::Limited,
        sources: vec![WORKOUT_SETS],
    })
}

/// Muscles that work hard on several days in a row. In a program that `repeats`, Monday
/// follows Sunday.
fn days_in_a_row(weeks: &Weeks, repeats: bool) -> Option<Comment> {
    // The muscles, and the lifts that train them, for each row of days.
    let mut rows: BTreeMap<Vec<Day>, (Vec<&str>, Vec<&str>)> = BTreeMap::new();
    for muscle in Muscle::ALL {
        let works = |lift: &Lift| {
            lift.muscles.direct.contains(&muscle)
                && lift.sets(|sets| sets.max_strength + sets.hypertrophy) > 0.0
        };
        let longest = weeks
            .iter()
            .map(|week| {
                let days = week.lifts().filter(|(_, lift)| works(lift));
                longest_row(&days.map(|(day, _)| day).collect(), repeats)
            })
            .rev()
            .max_by_key(Vec::len)
            .unwrap_or_default();
        if longest.len() < DAYS_IN_A_ROW {
            continue;
        }
        let (muscles, lifts) = rows.entry(longest.clone()).or_default();
        muscles.push(muscle.name());
        for (day, lift) in weeks.iter().flat_map(|week| week.lifts()) {
            if works(lift) && longest.contains(&day) && !lifts.contains(&lift.name.as_str()) {
                lifts.push(&lift.name);
            }
        }
    }
    if rows.is_empty() {
        return None;
    }
    let title = match rows.iter().next() {
        Some((days, (muscles, _))) if rows.len() == 1 => {
            format!("{} work hard {} days in a row", list(muscles), days.len())
        }
        _ => "Some muscles work hard several days in a row".to_owned(),
    };
    let rows: Vec<_> = rows
        .iter()
        .map(|(days, (muscles, lifts))| {
            let days: Vec<_> = days.iter().map(|day| format!("{day:?}")).collect();
            let muscles = capitalize(&list(muscles));
            format!("{muscles}: {} on {}.", list(lifts), list(&days))
        })
        .collect();
    Some(Comment {
        topic: Topic::DaysInARow,
        kind: CommentKind::Question,
        title: capitalize(&title),
        text: format!(
            "{} A day of rest in between is the usual advice, but two small studies found similar strength gains from three days in a row. If the later days go worse, move one of them or make it lighter.",
            rows.join(" ")
        ),
        basis: Basis::Coach,
        sources: vec![IN_A_ROW_12_WEEKS, IN_A_ROW_7_WEEKS],
    })
}

/// The most of these days that follow each other.
fn longest_row(days: &BTreeSet<Day>, repeats: bool) -> Vec<Day> {
    let count = Day::ALL.len();
    let row_from = |start: usize| -> Vec<Day> {
        let end = if repeats { start + count } else { count };
        (start..end)
            .map(|index| Day::ALL[index % count])
            .take_while(|day| days.contains(day))
            .collect()
    };
    // Of equally long rows, the first one.
    (0..count)
        .rev()
        .map(row_from)
        .max_by_key(Vec::len)
        .unwrap_or_default()
}

/// Lifts with more work in a week or a workout than Hristov's limits.
fn inol(weeks: &Weeks) -> Option<Comment> {
    let mut lifts = Vec::new();
    for name in names(weeks, |_| true) {
        let mut week_most = (0.0, 0);
        let mut workout_most = (0.0, 0, Day::Monday);
        for week in weeks {
            let mut total = 0.0;
            for (day, lift) in week.lifts_named(name) {
                let inol = lift.heaviness().inol;
                total += inol;
                if inol > workout_most.0 {
                    workout_most = (inol, week.number, day);
                }
            }
            if total > week_most.0 {
                week_most = (total, week.number);
            }
        }
        // Calculated limits can be a tiny bit off.
        let is_over = |inol: f64, limit: f64| inol > limit + 1e-6;
        if is_over(week_most.0, MAX_WEEKLY_INOL) {
            let (inol, week) = week_most;
            lifts.push(format!("{name} ({inol:.1} in week {week})"));
        } else if is_over(workout_most.0, MAX_WORKOUT_INOL) {
            let (inol, week, day) = workout_most;
            lifts.push(format!("{name} ({inol:.1} on {day:?} in week {week})"));
        }
    }
    if lifts.is_empty() {
        return None;
    }
    Some(Comment {
        topic: Topic::Inol,
        kind: CommentKind::Question,
        title: "A lot of work for one lift".to_owned(),
        text: format!(
            "INOL: {}. It combines reps and weight in one number. Hristo Hristov, a coach, advises against more than 4 for a lift in a week, and calls more than 2 in a workout brutal. We found no study that tested these limits. If you have done this much before and recovered, it can be fine.",
            list(&lifts)
        ),
        basis: Basis::Coach,
        sources: vec![INOL],
    })
}

/// Whether a long program has light weeks. Takes all weeks.
fn easier_weeks(weeks: &[DesignWeek]) -> Option<Comment> {
    let longest = weeks
        .split(|week| week.is_easy)
        .map(<[_]>::len)
        .max()
        .unwrap_or(0);
    let easy = weeks.iter().filter(|week| week.is_easy).count();
    let (kind, title, text) = if longest > MAX_WEEKS_WITHOUT_REST {
        (
            CommentKind::Question,
            format!("{longest} weeks in a row without a light one"),
            "Strength and physique athletes take an easier week about every 6 weeks on average. That is what they do, not proof that it works: in one trial, a week off halfway didn't help. Do you have a plan for when you get tired?",
        )
    } else if easy > 0 && longest > 0 {
        (
            CommentKind::Fits,
            format!(
                "{} of {} {} light",
                easy,
                weeks_text(weeks.len()),
                if easy == 1 { "is" } else { "are" }
            ),
            "Strength and physique athletes take an easier week about every 6 weeks on average. It gives time to recover, but in one trial, a week off halfway didn't add strength or muscle.",
        )
    } else {
        return None;
    };
    Some(Comment {
        topic: Topic::EasierWeeks,
        kind,
        title,
        text: text.to_owned(),
        basis: Basis::Coach,
        sources: vec![DELOAD_SURVEY, DELOAD_TRIAL],
    })
}

/// Joins names, such as `a, b and c`.
fn list(items: &[impl AsRef<str>]) -> String {
    let items: Vec<_> = items.iter().map(AsRef::as_ref).collect();
    match items.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => items.concat(),
    }
}

fn agree<'a>(items: &[&str], one: &'a str, several: &'a str) -> &'a str {
    if items.len() == 1 { one } else { several }
}

fn are(items: &[&str]) -> &'static str {
    agree(items, "is", "are")
}

fn weeks_text(weeks: usize) -> String {
    format!("{weeks} {}", if weeks == 1 { "week" } else { "weeks" })
}

fn capitalize(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// With at most one decimal.
fn number(value: f64) -> String {
    format!("{}", (value * 10.0).round() / 10.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Day::*;

    fn sets(sets: u8, reps: u8, percent: u8) -> SetGroup {
        SetGroup {
            sets,
            reps,
            percent_of_one_rep_max: Some(percent),
            reps_left: None,
            are_dropsets: false,
        }
    }

    /// Sets that leave two reps.
    fn hard(count: u8, reps: u8) -> SetGroup {
        SetGroup {
            percent_of_one_rep_max: None,
            reps_left: Some(2.0),
            ..sets(count, reps, 0)
        }
    }

    fn lift(name: &str, goal: Goal, muscle: Muscle, group: SetGroup) -> Lift {
        Lift {
            name: name.to_owned(),
            goal,
            muscles: Muscles {
                direct: vec![muscle],
                indirect: Vec::new(),
            },
            groups: vec![group],
        }
    }

    fn squat(group: SetGroup) -> Lift {
        lift("Squat", Goal::GeneralStrength, Muscle::Quads, group)
    }

    fn curl(group: SetGroup) -> Lift {
        lift("Curl", Goal::Bodybuilding, Muscle::Biceps, group)
    }

    fn snatch(group: SetGroup) -> Lift {
        lift("Snatch", Goal::Competition, Muscle::Glutes, group)
    }

    fn week(number: usize, is_easy: bool, workouts: &[(Day, &[Lift])]) -> DesignWeek {
        DesignWeek {
            number,
            is_easy,
            workouts: workouts
                .iter()
                .map(|&(day, lifts)| DesignWorkout {
                    day,
                    lifts: lifts.to_vec(),
                })
                .collect(),
        }
    }

    /// The same week several times.
    fn repeated(weeks: usize, workouts: &[(Day, &[Lift])]) -> Design {
        Design {
            weeks: (1..=weeks)
                .map(|number| week(number, false, workouts))
                .collect(),
            is_emerging: false,
        }
    }

    fn comments(design: &Design, goal: ProgramGoal, topic: Topic) -> Vec<Comment> {
        let mut comments = review(design, Some(goal)).comments;
        comments.retain(|comment| comment.topic == topic);
        comments
    }

    /// The kinds of the comments about a topic.
    fn kinds(design: &Design, goal: ProgramGoal, topic: Topic) -> Vec<CommentKind> {
        let comments = comments(design, goal, topic);
        comments.iter().map(|comment| comment.kind).collect()
    }

    use CommentKind::{Fits, Question};
    use ProgramGoal::{Hypertrophy, Strength, Weightlifting};

    #[test]
    fn the_sets_suggest_the_goal() {
        let goal = |lifts: &[Lift]| review(&repeated(1, &[(Monday, lifts)]), None).goal;
        assert_eq!(goal(&[squat(sets(5, 3, 84)), curl(hard(3, 8))]), Strength);
        assert_eq!(goal(&[squat(sets(6, 3, 74)), curl(hard(3, 8))]), Strength);
        assert_eq!(
            goal(&[squat(sets(3, 3, 84)), curl(hard(4, 8))]),
            Hypertrophy
        );
        assert_eq!(
            goal(&[snatch(sets(4, 2, 85)), squat(sets(8, 3, 84))]),
            Weightlifting
        );
        assert_eq!(
            goal(&[snatch(sets(3, 2, 85)), squat(sets(8, 3, 84))]),
            Strength
        );
    }

    #[test]
    fn a_chosen_goal_replaces_the_suggested_one() {
        let design = repeated(1, &[(Monday, &[curl(hard(3, 8))])]);
        let review = review(&design, Some(Strength));
        assert_eq!(
            (review.goal, review.suggested_goal),
            (Strength, Hypertrophy)
        );
    }

    #[test]
    fn weekly_sets_put_each_muscle_in_one_group() {
        let muscle = |muscle, sets| lift("Any", Goal::Bodybuilding, muscle, hard(sets, 10));
        let design = repeated(
            1,
            &[(
                Monday,
                &[
                    muscle(Muscle::Hamstrings, 4),
                    muscle(Muscle::Quads, 5),
                    muscle(Muscle::Chest, 10),
                    muscle(Muscle::Lats, 20),
                    muscle(Muscle::Biceps, 21),
                ],
            )],
        );
        let found = comments(&design, Hypertrophy, Topic::GrowthSets);
        let [good, some, low, many] = &found[..] else {
            panic!("{found:?}");
        };
        assert!(good.text.contains("lats (20)") && good.text.contains("chest (10)"));
        assert!(some.text.contains("quads (5)"));
        assert!(low.text.contains("hamstrings (4)") && low.text.contains("calves (0)"));
        assert!(many.text.contains("biceps (21)"));
        assert_eq!(
            [good.kind, some.kind, low.kind, many.kind],
            [Fits, Fits, Question, Question]
        );
        assert_eq!(comments(&design, Strength, Topic::GrowthSets), []);
    }

    #[test]
    fn light_weeks_are_left_out_unless_all_are_light() {
        let workouts: &[(Day, &[Lift])] = &[(Monday, &[curl(hard(10, 10))])];
        let light: &[(Day, &[Lift])] = &[(Monday, &[curl(hard(2, 10))])];
        let mut design = Design {
            weeks: vec![week(1, false, workouts), week(2, true, light)],
            is_emerging: false,
        };
        assert_eq!(review(&design, None).weeks, [1]);
        let found = comments(&design, Hypertrophy, Topic::GrowthSets);
        assert!(found[0].text.contains("biceps (10)"), "{found:?}");
        design.weeks.remove(0);
        assert_eq!(review(&design, None).weeks, [2]);
    }

    #[test]
    fn easy_sets_are_questioned_for_muscle_growth_only() {
        let easy = repeated(
            1,
            &[(Monday, &[squat(sets(6, 3, 74)), snatch(sets(6, 3, 65))])],
        );
        let found = comments(&easy, Hypertrophy, Topic::EasySets);
        assert_eq!(found[0].title, "Squat stops far from failure");
        assert_eq!(kinds(&easy, Strength, Topic::EasySets), []);
        let hard = repeated(1, &[(Monday, &[squat(hard(4, 8))])]);
        assert_eq!(kinds(&hard, Hypertrophy, Topic::EasySets), []);
    }

    #[test]
    fn half_of_the_weeks_need_three_heavy_sets() {
        let heavy: &[(Day, &[Lift])] = &[(Monday, &[squat(sets(3, 3, 80))])];
        let light: &[(Day, &[Lift])] = &[(Monday, &[squat(sets(6, 3, 74))])];
        let mut design = Design {
            weeks: vec![week(1, false, heavy), week(2, false, light)],
            is_emerging: false,
        };
        assert_eq!(kinds(&design, Strength, Topic::HeavySets), [Fits]);
        design.weeks.push(week(3, false, light));
        let found = comments(&design, Strength, Topic::HeavySets);
        assert_eq!(found[0].kind, Question);
        assert!(found[0].text.contains("Squat (1 of 3)"), "{found:?}");
        let two = repeated(1, &[(Monday, &[squat(sets(2, 3, 90))])]);
        assert_eq!(kinds(&two, Strength, Topic::HeavySets), [Question]);
    }

    #[test]
    fn strength_lifts_are_better_done_twice_a_week() {
        let press = lift(
            "Press",
            Goal::GeneralStrength,
            Muscle::FrontDelts,
            sets(4, 3, 84),
        );
        let day: &[Lift] = &[squat(sets(4, 3, 84)), press];
        let design = repeated(1, &[(Monday, day), (Thursday, &[squat(sets(4, 3, 84))])]);
        let found = comments(&design, Strength, Topic::Frequency);
        assert_eq!(found[0].title, "Squat is on two or more days");
        assert_eq!(found[1].title, "Press is on one day a week");
    }

    #[test]
    fn the_same_work_every_time_is_questioned_after_four_weeks() {
        let same = |weeks| repeated(weeks, &[(Monday, &[squat(sets(5, 3, 84))])]);
        assert_eq!(kinds(&same(3), Strength, Topic::Variation), []);
        assert_eq!(kinds(&same(4), Strength, Topic::Variation), [Question]);
        let days: &[(Day, &[Lift])] = &[
            (Monday, &[squat(sets(5, 3, 84))]),
            (Friday, &[squat(sets(4, 2, 91))]),
        ];
        assert_eq!(
            kinds(&repeated(4, days), Strength, Topic::Variation),
            [Fits]
        );
        // Repeating the week is the method.
        let emerging = Design {
            is_emerging: true,
            ..same(4)
        };
        assert_eq!(kinds(&emerging, Strength, Topic::Variation), []);
    }

    #[test]
    fn weightlifting_needs_heavy_lifts_and_strong_legs() {
        let light = repeated(1, &[(Monday, &[snatch(sets(6, 3, 79))])]);
        assert_eq!(
            kinds(&light, Weightlifting, Topic::HeavyCompetitionLifts),
            [Question]
        );
        assert_eq!(kinds(&light, Weightlifting, Topic::LegStrength), [Question]);
        let full = repeated(
            1,
            &[(Monday, &[snatch(sets(5, 2, 80)), squat(sets(3, 3, 84))])],
        );
        assert_eq!(
            kinds(&full, Weightlifting, Topic::HeavyCompetitionLifts),
            [Fits]
        );
        assert_eq!(kinds(&full, Weightlifting, Topic::LegStrength), [Fits]);
        // Pulls and push presses alone have nothing to compare with the chart.
        let pull = lift("Pull", Goal::MaxPower, Muscle::Glutes, sets(4, 3, 79));
        let pulls = repeated(1, &[(Monday, &[pull])]);
        assert_eq!(
            kinds(&pulls, Weightlifting, Topic::HeavyCompetitionLifts),
            []
        );
    }

    #[test]
    fn main_lifts_come_first() {
        let first = repeated(1, &[(Monday, &[squat(sets(4, 3, 84)), curl(hard(3, 8))])]);
        assert_eq!(kinds(&first, Strength, Topic::Order), [Fits]);
        let last = repeated(1, &[(Monday, &[curl(hard(3, 8)), squat(sets(4, 3, 84))])]);
        let found = comments(&last, Strength, Topic::Order);
        assert!(
            found[0].text.starts_with("Squat after Curl on Monday."),
            "{found:?}"
        );
        assert_eq!(kinds(&last, Hypertrophy, Topic::Order), []);
        // For weightlifting, squats are the supporting work.
        let squats_first = repeated(
            1,
            &[(Monday, &[squat(sets(4, 3, 84)), snatch(sets(4, 2, 85))])],
        );
        assert_eq!(
            kinds(&squats_first, Weightlifting, Topic::Order),
            [Question]
        );
        // There is nothing to put in order.
        assert_eq!(kinds(&squats_first, Strength, Topic::Order), []);
    }

    #[test]
    fn twelve_sets_for_a_muscle_in_a_workout_are_questioned() {
        let of = |count| repeated(2, &[(Monday, &[curl(hard(count, 10))])]);
        assert_eq!(kinds(&of(11), Hypertrophy, Topic::WorkoutSets), []);
        let found = comments(&of(12), Hypertrophy, Topic::WorkoutSets);
        assert!(found[0].text.contains("biceps (12 on Monday)"), "{found:?}");
    }

    #[test]
    fn three_hard_days_in_a_row_are_questioned() {
        let on = |weeks, days: &[Day]| {
            let squats = [squat(sets(4, 3, 84))];
            let workouts: Vec<(Day, &[Lift])> =
                days.iter().map(|&day| (day, &squats[..])).collect();
            comments(&repeated(weeks, &workouts), Strength, Topic::DaysInARow)
        };
        assert_eq!(on(2, &[Monday, Tuesday, Thursday, Friday]), []);
        let found = on(2, &[Monday, Tuesday, Wednesday, Friday]);
        assert_eq!(found[0].title, "Quads work hard 3 days in a row");
        assert!(
            found[0]
                .text
                .starts_with("Quads: Squat on Monday, Tuesday and Wednesday.")
        );
        // Monday only follows Sunday if there is another week.
        assert_eq!(on(1, &[Monday, Saturday, Sunday]), []);
        let found = on(2, &[Monday, Saturday, Sunday]);
        assert!(
            found[0]
                .text
                .starts_with("Quads: Squat on Saturday, Sunday and Monday.")
        );
        assert_eq!(on(2, &Day::ALL)[0].title, "Quads work hard 7 days in a row");
    }

    #[test]
    fn muscles_with_different_days_in_a_row_share_a_comment() {
        let day: &[Lift] = &[squat(sets(4, 3, 84)), curl(hard(3, 8))];
        let design = repeated(
            1,
            &[
                (Monday, &day[..1]),
                (Tuesday, day),
                (Wednesday, day),
                (Thursday, day),
            ],
        );
        let found = comments(&design, Strength, Topic::DaysInARow);
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].title,
            "Some muscles work hard several days in a row"
        );
        for row in [
            "Quads: Squat on Monday, Tuesday, Wednesday and Thursday.",
            "Biceps: Curl on Tuesday, Wednesday and Thursday.",
        ] {
            assert!(found[0].text.contains(row), "{found:?}");
        }
    }

    #[test]
    fn light_and_fast_sets_are_fine_on_days_in_a_row() {
        let lifts: &[Lift] = &[squat(sets(6, 3, 65)), snatch(sets(4, 2, 85))];
        let design = repeated(2, &[(Monday, lifts), (Tuesday, lifts), (Wednesday, lifts)]);
        assert_eq!(kinds(&design, Weightlifting, Topic::DaysInARow), []);
    }

    #[test]
    fn inol_is_questioned_above_the_limits() {
        // An INOL of 2 in each workout.
        let most: &[Lift] = &[squat(sets(8, 5, 80))];
        let two_days = repeated(1, &[(Monday, most), (Thursday, most)]);
        assert_eq!(kinds(&two_days, Strength, Topic::Inol), []);
        let three = repeated(1, &[(Monday, most), (Thursday, most), (Saturday, most)]);
        let found = comments(&three, Strength, Topic::Inol);
        assert!(found[0].text.contains("Squat (6.0 in week 1)"), "{found:?}");
        let one = repeated(1, &[(Monday, &[squat(sets(10, 5, 80))])]);
        let found = comments(&one, Strength, Topic::Inol);
        assert!(
            found[0].text.contains("Squat (2.5 on Monday in week 1)"),
            "{found:?}"
        );
    }

    #[test]
    fn nine_weeks_without_a_light_one_are_questioned() {
        let workouts: &[(Day, &[Lift])] = &[(Monday, &[squat(sets(4, 3, 84))])];
        let with_light = |numbers: &[usize], total: usize| Design {
            weeks: (1..=total)
                .map(|number| week(number, numbers.contains(&number), workouts))
                .collect(),
            is_emerging: false,
        };
        let kinds = |design: &Design| kinds(design, Strength, Topic::EasierWeeks);
        assert_eq!(kinds(&with_light(&[], 8)), []);
        assert_eq!(kinds(&with_light(&[], 9)), [Question]);
        assert_eq!(kinds(&with_light(&[9], 12)), [Fits]);
        assert_eq!(kinds(&with_light(&[1], 10)), [Question]);
        assert_eq!(kinds(&with_light(&[1, 2], 2)), []);
        let emerging = Design {
            is_emerging: true,
            ..with_light(&[], 9)
        };
        assert_eq!(kinds(&emerging), []);
    }

    #[test]
    fn an_empty_program_has_no_comments_that_fail() {
        for goal in [Strength, Hypertrophy, Weightlifting] {
            review(&Design::default(), Some(goal));
        }
    }

    #[test]
    fn names_are_listed_as_in_a_sentence() {
        assert_eq!(list(&["a"]), "a");
        assert_eq!(list(&["a", "b"]), "a and b");
        assert_eq!(list(&["a", "b", "c"]), "a, b and c");
    }
}
