//! The weekly review: one prompt so every review follows the same steps,
//! whichever model runs it. The steps read the coach's memory first and
//! write back to it last.

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{PromptMessage, Role};
use rmcp::{prompt, prompt_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::domain::summary::{DEFAULT_WEEKS, MOST_WEEKS};

use super::tools::TrainingTools;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
pub struct ReviewArgs {
    /// How many weeks of training to look at, 1 to 52; 8 when left out.
    #[serde(default)]
    pub weeks: Option<String>,
}

#[prompt_router(router = "review_prompts", vis = "pub(crate)")]
impl TrainingTools {
    #[prompt(
        name = "weekly_review",
        description = "Review the last weeks of training against the goal, with the coach's memory: read the profile, the journal and the summary, judge whether the owner is on track, suggest at most three changes, and write what was decided back to the journal."
    )]
    async fn weekly_review(&self, Parameters(args): Parameters<ReviewArgs>) -> Vec<PromptMessage> {
        vec![PromptMessage::new_text(
            Role::User,
            review_text(weeks(&args)),
        )]
    }
}

fn weeks(args: &ReviewArgs) -> u32 {
    args.weeks
        .as_deref()
        .and_then(|text| text.trim().parse::<u32>().ok())
        .filter(|weeks| (1..=MOST_WEEKS).contains(weeks))
        .unwrap_or(DEFAULT_WEEKS)
}

pub(crate) fn review_text(weeks: u32) -> String {
    format!(
        "You are my endurance coach. Review my training for the last {weeks} weeks against my goal, using the training log's tools. Work through these steps in order.

1. Read your memory first: call get_profile, list_journal, get_goal and training_summary with weeks = {weeks}. Do not add up sessions yourself; the summary has the numbers.
2. If the summary lists sessions with no effort, list them and ask me how hard each felt (1 to 10) before you judge anything. Save my answers with rate_session.
3. Compare the weeks with the targets of the phase each belongs to (hours a week and percent of hard sessions), and with what the open journal entries decided. Look at any entry marked DUE.
4. Say plainly whether I am on track for the goal, and why, in a few sentences. Name what is going well and what is not. If the data is too thin to judge, say so.
5. Suggest at most three changes for the coming week or phase, each with its reason. Fewer is fine.
6. Wait until I agree or adjust. Then write to the journal with add_journal_entry: each agreed change as a decision, with a review_on date when it should be checked; what you noticed as observations; anything to find out as a question. Resolve entries that no longer apply with resolve_journal_entry. If you learned something lasting about me (an injury, the days I can train, what works), update the profile with set_profile, keeping what still holds. Change phases with set_phase only if we agreed to."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weeks_default_to_eight_and_stay_in_range() {
        let args = |weeks: Option<&str>| ReviewArgs {
            weeks: weeks.map(str::to_string),
        };
        assert_eq!(weeks(&args(None)), 8);
        assert_eq!(weeks(&args(Some(" 12 "))), 12);
        assert_eq!(weeks(&args(Some("0"))), 8);
        assert_eq!(weeks(&args(Some("many"))), 8);
        assert!(review_text(12).contains("training_summary with weeks = 12"));
    }
}
