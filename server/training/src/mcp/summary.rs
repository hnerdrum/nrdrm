//! The summary tool: weeks of training as numbers and one line per week.

use chrono::{Duration, NaiveDate};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::{tool, tool_router, Json};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::domain::summary::{Summary, WeekSummary, DEFAULT_WEEKS, MOST_WEEKS};
use crate::router::summary::{load, Loaded, WEEKS};

use super::goals::{render_goal, render_phase, RenderedGoal, RenderedPhase};
use super::tools::TrainingTools;

/// How far back to list sessions without an effort.
const UNRATED_DAYS: i64 = 14;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct SummaryQuery {
    /// How many weeks up to and including this one, 1 to 52; default 8.
    #[serde(default)]
    pub weeks: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RenderedWeek {
    /// Such as `2026-W48`.
    pub week: String,
    pub monday: NaiveDate,
    /// The current week, so far.
    pub partial: bool,
    /// Run, ride and ski; strength has no time.
    pub hours: f64,
    pub run_hours: f64,
    pub ride_hours: f64,
    pub ski_hours: f64,
    pub ski_kilometres: f64,
    pub strength_sessions: u32,
    pub load: u32,
    pub sessions: u32,
    pub easy: u32,
    pub moderate: u32,
    pub hard: u32,
    pub unrated: u32,
    /// Percent of rated sessions that were hard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hard_percent: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_hours: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_hard_percent: Option<u8>,
    pub line: String,
}

/// A recent session with no effort yet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Unrated {
    pub id: Uuid,
    pub on_date: NaiveDate,
    pub sport: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<f64>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct RenderedSummary {
    #[serde(skip_serializing_if = "Option::is_none")]
    goal: Option<RenderedGoal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    current_phase: Option<RenderedPhase>,
    weeks: Vec<RenderedWeek>,
    average_hours: f64,
    average_load: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    average_hard_percent: Option<u8>,
    /// Sessions from the last two weeks with no effort.
    unrated: Vec<Unrated>,
    text: String,
}

#[tool_router(router = summary_router, vis = "pub(crate)")]
impl TrainingTools {
    #[tool(
        description = "The training as numbers, week by week (Monday to Sunday), up to and including this week: hours by sport, load (effort × minutes), sessions by effort (easy 1–4, moderate 5–6, hard 7–10, unrated), the longest session, and each week's phase targets. A header has the goal, the days to go, the current phase and the averages over full weeks. Strength sessions have no time, so they count as sessions but add no hours or load. It also lists recent sessions with no effort. Use it instead of adding up sessions yourself.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn training_summary(
        &self,
        Parameters(query): Parameters<SummaryQuery>,
    ) -> Result<Json<RenderedSummary>, String> {
        let weeks = query.weeks.unwrap_or(DEFAULT_WEEKS);
        if !(1..=MOST_WEEKS).contains(&weeks) {
            return Err(WEEKS.to_string());
        }
        let today = self.clock.today();
        let loaded = load(&self.db, today, weeks)
            .await
            .map_err(|()| "Couldn't reach the training log.".to_string())?;
        Ok(Json(render_summary(&loaded, today)))
    }
}

fn render_summary(loaded: &Loaded, today: NaiveDate) -> RenderedSummary {
    let summary = &loaded.summary;
    let goal = loaded.goal.as_ref().map(|goal| render_goal(goal, today));
    let current_phase = loaded
        .phases
        .iter()
        .find(|phase| phase.draft.contains(today))
        .map(|phase| render_phase(phase, today));
    let weeks: Vec<RenderedWeek> = summary.weeks.iter().map(render_week).collect();
    let unrated: Vec<Unrated> = loaded
        .sessions
        .iter()
        .filter(|session| {
            session.effort.is_none() && session.on_date > today - Duration::days(UNRATED_DAYS)
        })
        .map(|session| Unrated {
            id: session.id,
            on_date: session.on_date,
            sport: session.body.sport().as_str().to_string(),
            minutes: session
                .body
                .totals()
                .map(|(_, duration)| f64::from(duration) / 60.0),
        })
        .collect();
    let text = describe(
        summary,
        goal.as_ref(),
        current_phase.as_ref(),
        &weeks,
        &unrated,
    );
    RenderedSummary {
        goal,
        current_phase,
        average_hours: hours(summary.average.seconds),
        average_load: summary.average.load,
        average_hard_percent: summary.average.hard_share,
        weeks,
        unrated,
        text,
    }
}

fn describe(
    summary: &Summary,
    goal: Option<&RenderedGoal>,
    phase: Option<&RenderedPhase>,
    weeks: &[RenderedWeek],
    unrated: &[Unrated],
) -> String {
    let mut lines = Vec::new();
    lines.push(match goal {
        Some(goal) => format!("Goal: {}", goal.text),
        None => "No goal ahead.".to_string(),
    });
    lines.push(match phase {
        Some(phase) => format!("Phase now: {}", phase.text),
        None if goal.is_some() => "No phase now.".to_string(),
        None => String::new(),
    });
    let average = &summary.average;
    lines.push(match average.full_weeks {
        0 => format!(
            "{} weeks from {} to {}. No full week yet.",
            weeks.len(),
            summary.from,
            summary.today
        ),
        full => {
            let mut line = format!(
                "{} weeks from {} to {}. Over the {}: {} h and load {} a week, {} sessions",
                weeks.len(),
                summary.from,
                summary.today,
                if full == 1 {
                    "full week".to_string()
                } else {
                    format!("{full} full weeks")
                },
                number(hours(average.seconds)),
                average.load,
                number((average.sessions * 10.0).round() / 10.0),
            );
            if let Some(share) = average.hard_share {
                line.push_str(&format!(", {share} % hard"));
            }
            line.push('.');
            line
        }
    });
    lines.extend(weeks.iter().map(|week| week.line.clone()));
    if !unrated.is_empty() {
        let listed: Vec<String> = unrated
            .iter()
            .map(|session| format!("{} {} ({})", session.sport, session.on_date, session.id))
            .collect();
        lines.push(format!(
            "No effort yet on {} recent sessions: {}. Ask the owner, then use rate_session.",
            unrated.len(),
            listed.join(", ")
        ));
    }
    lines.retain(|line| !line.is_empty());
    lines.join("\n")
}

fn render_week(week: &WeekSummary) -> RenderedWeek {
    let label = format!("{}-W{:02}", week.monday.format("%G"), week.week);
    let mut sports = Vec::new();
    for (name, seconds) in [
        ("ski", week.ski_seconds),
        ("run", week.run_seconds),
        ("ride", week.ride_seconds),
    ] {
        if seconds > 0 {
            sports.push(format!("{name} {}", number(hours(seconds))));
        }
    }
    let mut line = format!("{label}  {} h", number(hours(week.seconds)));
    if !sports.is_empty() {
        line.push_str(&format!(" ({})", sports.join(", ")));
    }
    if week.strength_sessions > 0 {
        line.push_str(&format!(" + {} strength", week.strength_sessions));
    }
    line.push_str(&format!("  load {}", week.load));
    if week.sessions > 0 {
        line.push_str(&format!(
            "  {} easy / {} moderate / {} hard",
            week.easy, week.moderate, week.hard
        ));
        if week.unrated > 0 {
            line.push_str(&format!(" / {} unrated", week.unrated));
        }
    } else {
        line.push_str("  no sessions");
    }
    if let Some(longest) = &week.longest {
        line.push_str(&format!(
            "  longest {} {} {} km",
            longest.sport.as_str(),
            clock(longest.seconds),
            number((f64::from(longest.metres) / 100.0).round() / 10.0)
        ));
    }
    if let Some(phase) = &week.phase {
        line.push_str(&format!(
            "  [{}: {} h, {} % hard]",
            phase.name,
            number(f64::from(phase.weekly_minutes) / 60.0),
            phase.hard_share
        ));
    }
    if week.partial {
        line.push_str("  (so far)");
    }
    RenderedWeek {
        week: label,
        monday: week.monday,
        partial: week.partial,
        hours: hours(week.seconds),
        run_hours: hours(week.run_seconds),
        ride_hours: hours(week.ride_seconds),
        ski_hours: hours(week.ski_seconds),
        ski_kilometres: f64::from(week.ski_metres) / 1000.0,
        strength_sessions: week.strength_sessions,
        load: week.load,
        sessions: week.sessions,
        easy: week.easy,
        moderate: week.moderate,
        hard: week.hard,
        unrated: week.unrated,
        hard_percent: week.hard_share(),
        phase: week.phase.as_ref().map(|phase| phase.name.clone()),
        target_hours: week
            .phase
            .as_ref()
            .map(|phase| f64::from(phase.weekly_minutes) / 60.0),
        target_hard_percent: week.phase.as_ref().map(|phase| phase.hard_share),
        line,
    }
}

/// Hours to one decimal.
fn hours(seconds: u32) -> f64 {
    (f64::from(seconds) / 360.0).round() / 10.0
}

fn number(value: f64) -> String {
    format!("{value:.2}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

fn clock(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 3600, seconds / 60 % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::effort::Effort;
    use crate::domain::phase::PhaseDraft;
    use crate::domain::session::SessionBody;
    use crate::domain::summary::{summarize, SummarySession};

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    #[test]
    fn a_week_reads_as_one_line() {
        let ski = |day: u32, minutes: u32, km: u32, effort: Option<u8>| SummarySession {
            on_date: date(2026, 11, day),
            body: SessionBody::Ski {
                distance: km * 1000,
                duration: minutes * 60,
                blocks: vec![],
            },
            effort: effort.map(|value| Effort::new(value).unwrap()),
        };
        let run = SummarySession {
            on_date: date(2026, 11, 18),
            body: SessionBody::Run {
                distance: 10_000,
                duration: 90 * 60,
                blocks: vec![],
            },
            effort: Some(Effort::new(8).unwrap()),
        };
        let phases = [PhaseDraft {
            name: "Base".into(),
            starts_on: date(2026, 11, 1),
            ends_on: date(2026, 12, 31),
            weekly_minutes: 480,
            hard_share: 20,
            focus: None,
        }];
        let summary = summarize(
            &[ski(16, 130, 32, Some(4)), ski(21, 80, 18, None), run],
            &phases,
            date(2026, 11, 25),
            2,
        );
        let first = render_week(&summary.weeks[0]);
        assert_eq!(first.week, "2026-W47");
        assert_eq!(
            first.line,
            "2026-W47  5 h (ski 3.5, run 1.5)  load 1240  1 easy / 0 moderate / 1 hard / 1 unrated  longest ski 2:10 32 km  [Base: 8 h, 20 % hard]"
        );
        assert_eq!(first.hard_percent, Some(50));
        let second = render_week(&summary.weeks[1]);
        assert_eq!(
            second.line,
            "2026-W48  0 h  load 0  no sessions  [Base: 8 h, 20 % hard]  (so far)"
        );
    }
}
