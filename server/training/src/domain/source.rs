use std::io::Write;

use diesel::deserialize::{self, FromSql, FromSqlRow};
use diesel::expression::AsExpression;
use diesel::pg::{Pg, PgValue};
use diesel::serialize::{self, IsNull, Output, ToSql};
use serde::{Deserialize, Serialize};

use crate::database::schema::sql_types;

/// Where an imported session came from. A manual session has no source.
/// The provider and activity id together are unique.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivitySource {
    pub provider: ActivityProvider,
    pub activity_id: String,
}

/// Numbers the watch recorded for an imported session. Context only: none
/// of them feeds the summary.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Measures {
    /// Beats per minute.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub average_heart_rate: Option<u16>,
    /// Beats per minute.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_heart_rate: Option<u16>,
    /// Metres climbed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elevation_gain: Option<u32>,
}

impl Measures {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Measures from the watch's numbers, dropping any that can't be right.
    pub fn from_watch(
        average_heart_rate: Option<f64>,
        max_heart_rate: Option<f64>,
        elevation_gain: Option<f64>,
    ) -> Self {
        let beats = |value: Option<f64>| {
            value
                .filter(|value| value.is_finite() && *value >= 1.0 && *value < 300.0)
                .map(|value| value.round() as u16)
        };
        Self {
            average_heart_rate: beats(average_heart_rate),
            max_heart_rate: beats(max_heart_rate),
            elevation_gain: elevation_gain
                .filter(|value| value.is_finite() && *value >= 0.0 && *value < 100_000.0)
                .map(|value| value.round() as u32),
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, AsExpression, FromSqlRow, Serialize, Deserialize,
)]
#[diesel(sql_type = sql_types::ActivityProvider)]
#[serde(rename_all = "lowercase")]
pub enum ActivityProvider {
    Garmin,
}

impl ActivityProvider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Garmin => "garmin",
        }
    }
}

impl ToSql<sql_types::ActivityProvider, Pg> for ActivityProvider {
    fn to_sql<'b>(&'b self, out: &mut Output<'b, '_, Pg>) -> serialize::Result {
        out.write_all(self.as_str().as_bytes())?;
        Ok(IsNull::No)
    }
}

impl FromSql<sql_types::ActivityProvider, Pg> for ActivityProvider {
    fn from_sql(value: PgValue<'_>) -> deserialize::Result<Self> {
        match value.as_bytes() {
            b"garmin" => Ok(Self::Garmin),
            other => Err(format!(
                "unrecognized activity provider: {}",
                String::from_utf8_lossy(other)
            )
            .into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_keep_only_believable_numbers() {
        let measures = Measures::from_watch(Some(142.4), Some(171.6), Some(310.2));
        assert_eq!(
            measures,
            Measures {
                average_heart_rate: Some(142),
                max_heart_rate: Some(172),
                elevation_gain: Some(310),
            }
        );
        let odd = Measures::from_watch(Some(0.0), Some(f64::NAN), Some(-4.0));
        assert!(odd.is_empty());
        assert!(Measures::from_watch(None, None, None).is_empty());
    }

    #[test]
    fn garmin_is_the_provider_name() {
        assert_eq!(ActivityProvider::Garmin.as_str(), "garmin");
        let json = serde_json::to_value(ActivityProvider::Garmin).unwrap();
        assert_eq!(json, serde_json::json!("garmin"));
        let parsed: ActivityProvider = serde_json::from_value(json).unwrap();
        assert_eq!(parsed, ActivityProvider::Garmin);
    }
}
