//! A phase is a dated part of the training towards a goal (base, build,
//! race-specific, taper), with weekly targets for hours and for the share of
//! hard sessions, and a focus in words. Phases of one goal do not overlap.
//! It is not a block: a block is part of one session.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::goal::GoalDraft;

/// The longest phase name, in characters.
pub const NAME_LIMIT: usize = 60;
/// The longest focus, in characters.
pub const FOCUS_LIMIT: usize = 500;
/// The most hours a week a phase may ask for.
pub const MOST_WEEKLY_MINUTES: u32 = 40 * 60;

const NAME: &str = "Name the phase";
const NAME_TOO_LONG: &str = "A phase name is at most 60 characters";
const DATES: &str = "A phase ends on or after the day it starts";
const AFTER_EVENT: &str = "A phase ends on or before the goal's event";
const HOURS: &str = "Give the weekly hours, more than 0 and at most 40";
const HARD_SHARE: &str = "The hard share is a percent from 0 to 100";
const FOCUS_TOO_LONG: &str = "A focus is at most 500 characters";

/// A phase as it is stored, without its id and goal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PhaseDraft {
    pub name: String,
    pub starts_on: NaiveDate,
    pub ends_on: NaiveDate,
    /// The hours a week to train, in minutes.
    pub weekly_minutes: u32,
    /// The percent of sessions that should be hard (effort 7–10).
    pub hard_share: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<String>,
}

impl PhaseDraft {
    /// The draft as it is stored, or why it can't be a phase of `goal`.
    pub fn accepted(self, goal: &GoalDraft) -> Result<Self, &'static str> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(NAME);
        }
        if name.chars().count() > NAME_LIMIT {
            return Err(NAME_TOO_LONG);
        }
        if self.ends_on < self.starts_on {
            return Err(DATES);
        }
        if self.ends_on > goal.event_date {
            return Err(AFTER_EVENT);
        }
        if self.weekly_minutes == 0 || self.weekly_minutes > MOST_WEEKLY_MINUTES {
            return Err(HOURS);
        }
        if self.hard_share > 100 {
            return Err(HARD_SHARE);
        }
        let focus = match self.focus.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(focus) if focus.chars().count() > FOCUS_LIMIT => return Err(FOCUS_TOO_LONG),
            Some(focus) => Some(focus.to_string()),
        };
        Ok(Self {
            name: name.to_string(),
            focus,
            ..self
        })
    }

    pub fn contains(&self, day: NaiveDate) -> bool {
        self.starts_on <= day && day <= self.ends_on
    }

    fn overlaps(&self, other: &PhaseDraft) -> bool {
        self.starts_on <= other.ends_on && other.starts_on <= self.ends_on
    }
}

/// The first of `others` that shares a day with `draft`.
pub fn overlapping<'a, T>(
    draft: &PhaseDraft,
    others: &'a [T],
    phase: impl Fn(&T) -> &PhaseDraft,
) -> Option<&'a T> {
    others.iter().find(|other| draft.overlaps(phase(other)))
}

/// The phase that contains `day`, if any.
pub fn phase_on<T>(phases: &[T], day: NaiveDate, phase: impl Fn(&T) -> &PhaseDraft) -> Option<&T> {
    phases.iter().find(|item| phase(item).contains(day))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::session::Sport;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn goal() -> GoalDraft {
        GoalDraft {
            name: "Birkebeinerrennet 2027".into(),
            event_date: date(2027, 3, 20),
            sport: Sport::Ski,
            distance: 54_000,
            target_duration: 13_500,
            note: None,
        }
    }

    fn build() -> PhaseDraft {
        PhaseDraft {
            name: " Build ".into(),
            starts_on: date(2027, 1, 4),
            ends_on: date(2027, 2, 14),
            weekly_minutes: 480,
            hard_share: 20,
            focus: Some("  Long classic skis, threshold intervals.  ".into()),
        }
    }

    #[test]
    fn a_phase_is_trimmed() {
        let phase = build().accepted(&goal()).unwrap();
        assert_eq!(phase.name, "Build");
        assert_eq!(
            phase.focus.as_deref(),
            Some("Long classic skis, threshold intervals.")
        );
    }

    #[test]
    fn a_phase_fits_before_the_event() {
        let reject = |phase: PhaseDraft| phase.accepted(&goal()).unwrap_err();
        assert_eq!(
            reject(PhaseDraft {
                name: " ".into(),
                ..build()
            }),
            NAME
        );
        assert_eq!(
            reject(PhaseDraft {
                ends_on: date(2027, 1, 3),
                ..build()
            }),
            DATES
        );
        assert_eq!(
            reject(PhaseDraft {
                ends_on: date(2027, 3, 21),
                ..build()
            }),
            AFTER_EVENT
        );
        assert!(PhaseDraft {
            ends_on: date(2027, 3, 20),
            ..build()
        }
        .accepted(&goal())
        .is_ok());
        assert_eq!(
            reject(PhaseDraft {
                weekly_minutes: 0,
                ..build()
            }),
            HOURS
        );
        assert_eq!(
            reject(PhaseDraft {
                weekly_minutes: 2401,
                ..build()
            }),
            HOURS
        );
        assert_eq!(
            reject(PhaseDraft {
                hard_share: 101,
                ..build()
            }),
            HARD_SHARE
        );
    }

    #[test]
    fn phases_that_share_a_day_overlap() {
        let base = PhaseDraft {
            name: "Base".into(),
            starts_on: date(2026, 11, 2),
            ends_on: date(2027, 1, 3),
            ..build()
        };
        let others = vec![base.clone()];
        assert_eq!(overlapping(&build(), &others, |phase| phase), None);
        let early = PhaseDraft {
            starts_on: date(2027, 1, 3),
            ..build()
        };
        assert_eq!(overlapping(&early, &others, |phase| phase), Some(&base));
    }

    #[test]
    fn the_phase_on_a_day_contains_it() {
        let phases = vec![build()];
        assert!(phase_on(&phases, date(2027, 1, 4), |phase| phase).is_some());
        assert!(phase_on(&phases, date(2027, 2, 14), |phase| phase).is_some());
        assert!(phase_on(&phases, date(2027, 2, 15), |phase| phase).is_none());
    }
}
