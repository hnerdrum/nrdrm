//! Weeks of training reduced to numbers, compared with the phase each week
//! belongs to. The coach reads these numbers; it does not add them up.
//!
//! A strength session has no time, so it counts as a session and in its
//! effort band but adds nothing to hours or load.

use chrono::{Datelike, Duration, NaiveDate};
use serde::Serialize;

use super::effort::{Band, Effort};
use super::phase::PhaseDraft;
use super::session::{SessionBody, Sport};

pub const DEFAULT_WEEKS: u32 = 8;
pub const MOST_WEEKS: u32 = 52;

/// One logged session as the summary needs it.
#[derive(Debug, Clone, PartialEq)]
pub struct SummarySession {
    pub on_date: NaiveDate,
    pub body: SessionBody,
    pub effort: Option<Effort>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    /// The Monday of the first week.
    pub from: NaiveDate,
    pub today: NaiveDate,
    /// Oldest first; the last one is the current, partial week.
    pub weeks: Vec<WeekSummary>,
    /// Over the full weeks only.
    pub average: Average,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WeekSummary {
    pub monday: NaiveDate,
    /// ISO week number.
    pub week: u32,
    /// The current week, so far.
    pub partial: bool,
    pub run_seconds: u32,
    pub ride_seconds: u32,
    pub ski_seconds: u32,
    pub ski_metres: u32,
    pub strength_sessions: u32,
    /// Run, ride and ski time.
    pub seconds: u32,
    /// Effort × minutes over the rated sessions that have a time.
    pub load: u32,
    pub sessions: u32,
    pub easy: u32,
    pub moderate: u32,
    pub hard: u32,
    pub unrated: u32,
    /// The longest run, ride or ski by time.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub longest: Option<Longest>,
    /// The phase that covers most of the week, and what it asks for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phase: Option<PhaseTarget>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Longest {
    pub on_date: NaiveDate,
    pub sport: Sport,
    pub seconds: u32,
    pub metres: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhaseTarget {
    pub name: String,
    pub weekly_minutes: u32,
    pub hard_share: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Average {
    pub full_weeks: u32,
    pub seconds: u32,
    pub load: u32,
    pub sessions: f64,
    /// Percent of rated sessions that were hard.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hard_share: Option<u8>,
}

impl WeekSummary {
    fn new(monday: NaiveDate, partial: bool) -> Self {
        Self {
            monday,
            week: monday.iso_week().week(),
            partial,
            run_seconds: 0,
            ride_seconds: 0,
            ski_seconds: 0,
            ski_metres: 0,
            strength_sessions: 0,
            seconds: 0,
            load: 0,
            sessions: 0,
            easy: 0,
            moderate: 0,
            hard: 0,
            unrated: 0,
            longest: None,
            phase: None,
        }
    }

    /// Percent of the rated sessions that were hard.
    pub fn hard_share(&self) -> Option<u8> {
        share(self.hard, self.easy + self.moderate + self.hard)
    }

    fn add(&mut self, session: &SummarySession) {
        self.sessions += 1;
        match session.effort.map(Effort::band) {
            Some(Band::Easy) => self.easy += 1,
            Some(Band::Moderate) => self.moderate += 1,
            Some(Band::Hard) => self.hard += 1,
            None => self.unrated += 1,
        }
        let Some((distance, duration)) = session.body.totals() else {
            self.strength_sessions += 1;
            return;
        };
        match session.body.sport() {
            Sport::Run => self.run_seconds += duration,
            Sport::Ride => self.ride_seconds += duration,
            Sport::Ski => {
                self.ski_seconds += duration;
                self.ski_metres += distance;
            }
            Sport::Strength => {}
        }
        self.seconds += duration;
        if let Some(effort) = session.effort {
            self.load += effort.load(duration);
        }
        if self
            .longest
            .as_ref()
            .is_none_or(|longest| duration > longest.seconds)
        {
            self.longest = Some(Longest {
                on_date: session.on_date,
                sport: session.body.sport(),
                seconds: duration,
                metres: distance,
            });
        }
    }
}

pub fn monday_of(date: NaiveDate) -> NaiveDate {
    date - Duration::days(i64::from(date.weekday().num_days_from_monday()))
}

/// The first day `summarize` needs sessions from.
pub fn first_day(today: NaiveDate, weeks: u32) -> NaiveDate {
    monday_of(today) - Duration::weeks(i64::from(weeks.clamp(1, MOST_WEEKS)) - 1)
}

/// `weeks` weeks up to and including the one with `today`, with each week's
/// phase taken from `phases`.
pub fn summarize(
    sessions: &[SummarySession],
    phases: &[PhaseDraft],
    today: NaiveDate,
    weeks: u32,
) -> Summary {
    let from = first_day(today, weeks);
    let this_monday = monday_of(today);
    let mut summaries: Vec<WeekSummary> = std::iter::successors(Some(from), |monday| {
        Some(*monday + Duration::weeks(1)).filter(|next| *next <= this_monday)
    })
    .map(|monday| WeekSummary::new(monday, monday == this_monday))
    .collect();
    for session in sessions {
        if session.on_date < from || session.on_date > today {
            continue;
        }
        let index = ((monday_of(session.on_date) - from).num_days() / 7) as usize;
        summaries[index].add(session);
    }
    for week in &mut summaries {
        week.phase = covering(phases, week.monday).map(|phase| PhaseTarget {
            name: phase.name.clone(),
            weekly_minutes: phase.weekly_minutes,
            hard_share: phase.hard_share,
        });
    }
    let average = average(&summaries);
    Summary {
        from,
        today,
        weeks: summaries,
        average,
    }
}

/// The phase that covers most days of the week starting `monday`; the
/// earlier one on a tie.
fn covering(phases: &[PhaseDraft], monday: NaiveDate) -> Option<&PhaseDraft> {
    let days = |phase: &PhaseDraft| {
        (0..7)
            .filter(|day| phase.contains(monday + Duration::days(*day)))
            .count()
    };
    let mut best: Option<(&PhaseDraft, usize)> = None;
    for phase in phases {
        let covered = days(phase);
        if covered == 0 {
            continue;
        }
        let better = match best {
            None => true,
            Some((current, most)) => {
                covered > most || (covered == most && phase.starts_on < current.starts_on)
            }
        };
        if better {
            best = Some((phase, covered));
        }
    }
    best.map(|(phase, _)| phase)
}

fn average(weeks: &[WeekSummary]) -> Average {
    let full: Vec<&WeekSummary> = weeks.iter().filter(|week| !week.partial).collect();
    let count = full.len() as u32;
    if count == 0 {
        return Average::default();
    }
    let sum = |field: fn(&WeekSummary) -> u32| full.iter().map(|week| field(week)).sum::<u32>();
    let rated = sum(|week| week.easy + week.moderate + week.hard);
    Average {
        full_weeks: count,
        seconds: sum(|week| week.seconds) / count,
        load: sum(|week| week.load) / count,
        sessions: f64::from(sum(|week| week.sessions)) / f64::from(count),
        hard_share: share(sum(|week| week.hard), rated),
    }
}

fn share(part: u32, whole: u32) -> Option<u8> {
    (whole > 0).then(|| ((f64::from(part) * 100.0 / f64::from(whole)).round()) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::session::{Block, Exercise, ExerciseSet};

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn ski(on_date: NaiveDate, minutes: u32, km: u32, effort: Option<u8>) -> SummarySession {
        SummarySession {
            on_date,
            body: SessionBody::Ski {
                distance: km * 1000,
                duration: minutes * 60,
                blocks: vec![],
            },
            effort: effort.map(|value| Effort::new(value).unwrap()),
        }
    }

    fn run(on_date: NaiveDate, minutes: u32, effort: Option<u8>) -> SummarySession {
        SummarySession {
            on_date,
            body: SessionBody::Run {
                distance: 10_000,
                duration: minutes * 60,
                blocks: vec![],
            },
            effort: effort.map(|value| Effort::new(value).unwrap()),
        }
    }

    fn strength(on_date: NaiveDate, effort: Option<u8>) -> SummarySession {
        SummarySession {
            on_date,
            body: SessionBody::Strength {
                blocks: vec![Block::Exercise(Exercise {
                    name: "squat".into(),
                    sets: vec![ExerciseSet::Reps {
                        reps: 5,
                        weight: 100.0,
                    }],
                })],
            },
            effort: effort.map(|value| Effort::new(value).unwrap()),
        }
    }

    fn phase(name: &str, starts_on: NaiveDate, ends_on: NaiveDate) -> PhaseDraft {
        PhaseDraft {
            name: name.into(),
            starts_on,
            ends_on,
            weekly_minutes: 480,
            hard_share: 20,
            focus: None,
        }
    }

    // Sunday 29 November 2026 is in ISO week 48; its Monday is the 23rd.
    fn today() -> NaiveDate {
        date(2026, 11, 29)
    }

    #[test]
    fn the_weeks_run_monday_to_sunday_up_to_today() {
        let summary = summarize(&[], &[], date(2026, 11, 25), 3);
        assert_eq!(summary.from, date(2026, 11, 9));
        let mondays: Vec<NaiveDate> = summary.weeks.iter().map(|week| week.monday).collect();
        assert_eq!(
            mondays,
            [date(2026, 11, 9), date(2026, 11, 16), date(2026, 11, 23)]
        );
        assert_eq!(summary.weeks[2].week, 48);
        assert!(summary.weeks[2].partial);
        assert!(!summary.weeks[1].partial);
        assert_eq!(summarize(&[], &[], today(), 0).weeks.len(), 1);
        assert_eq!(summarize(&[], &[], today(), 99).weeks.len(), 52);
    }

    #[test]
    fn a_week_adds_up_time_load_and_bands() {
        let sessions = [
            ski(date(2026, 11, 16), 120, 30, Some(4)),
            ski(date(2026, 11, 21), 150, 32, Some(5)),
            run(date(2026, 11, 18), 45, Some(8)),
            run(date(2026, 11, 19), 30, None),
            strength(date(2026, 11, 20), Some(7)),
            // Outside the range, and in the future.
            ski(date(2026, 11, 8), 60, 12, Some(3)),
            ski(date(2026, 11, 30), 60, 12, Some(3)),
        ];
        let summary = summarize(&sessions, &[], today(), 2);
        let week = &summary.weeks[0];
        assert_eq!(week.ski_seconds, 270 * 60);
        assert_eq!(week.ski_metres, 62_000);
        assert_eq!(week.run_seconds, 75 * 60);
        assert_eq!(week.seconds, 345 * 60);
        assert_eq!(week.strength_sessions, 1);
        assert_eq!(week.sessions, 5);
        assert_eq!(week.load, 4 * 120 + 5 * 150 + 8 * 45);
        assert_eq!(
            (week.easy, week.moderate, week.hard, week.unrated),
            (1, 1, 2, 1)
        );
        assert_eq!(week.hard_share(), Some(50));
        let longest = week.longest.as_ref().unwrap();
        assert_eq!(
            (longest.sport, longest.seconds, longest.metres),
            (Sport::Ski, 9_000, 32_000)
        );
        assert_eq!(summary.weeks[1].sessions, 0);
        assert!(summary.weeks[1].longest.is_none());
    }

    #[test]
    fn a_week_takes_the_phase_that_covers_most_of_it() {
        let phases = [
            phase("Base", date(2026, 10, 1), date(2026, 11, 18)),
            phase("Build", date(2026, 11, 19), date(2027, 1, 31)),
        ];
        let summary = summarize(&[], &phases, today(), 4);
        let names: Vec<Option<&str>> = summary
            .weeks
            .iter()
            .map(|week| week.phase.as_ref().map(|phase| phase.name.as_str()))
            .collect();
        // 2–8 Nov Base; 9–15 Base; 16–22 Build has 4 days to Base's 3; 23–29 Build.
        assert_eq!(
            names,
            [Some("Base"), Some("Base"), Some("Build"), Some("Build")]
        );
        let none = summarize(
            &[],
            &[phase("Taper", date(2027, 3, 1), date(2027, 3, 20))],
            today(),
            1,
        );
        assert!(none.weeks[0].phase.is_none());
    }

    #[test]
    fn the_average_leaves_out_the_partial_week() {
        let sessions = [
            ski(date(2026, 11, 10), 120, 30, Some(4)),
            ski(date(2026, 11, 17), 240, 50, Some(8)),
            ski(date(2026, 11, 24), 600, 99, Some(9)),
        ];
        let average = summarize(&sessions, &[], today(), 3).average;
        assert_eq!(average.full_weeks, 2);
        assert_eq!(average.seconds, 180 * 60);
        assert_eq!(average.load, (480 + 1920) / 2);
        assert_eq!(average.sessions, 1.0);
        assert_eq!(average.hard_share, Some(50));
        assert_eq!(summarize(&[], &[], today(), 1).average, Average::default());
    }
}
