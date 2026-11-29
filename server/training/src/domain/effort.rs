//! How a session felt: its effort, 1 to 10, and a short note. Neither is
//! part of the body, so a preset carries neither.

use serde::{Deserialize, Serialize};

pub const NOTE_LIMIT: usize = 500;

pub const EFFORT: &str = "Effort is a whole number from 1 to 10";
pub const NOTE: &str = "A note can't be over 500 characters";

/// How hard a whole session felt, 1 to 10. Easy is 1–4, moderate 5–6 and
/// hard 7–10.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct Effort(u8);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Band {
    Easy,
    Moderate,
    Hard,
}

impl Effort {
    pub fn new(value: u8) -> Result<Self, &'static str> {
        if (1..=10).contains(&value) {
            Ok(Self(value))
        } else {
            Err(EFFORT)
        }
    }

    pub fn value(self) -> u8 {
        self.0
    }

    pub fn band(self) -> Band {
        match self.0 {
            1..=4 => Band::Easy,
            5..=6 => Band::Moderate,
            _ => Band::Hard,
        }
    }

    /// Effort × minutes for a session that took `seconds`, rounded to a
    /// whole number.
    pub fn load(self, seconds: u32) -> u32 {
        (f64::from(self.0) * f64::from(seconds) / 60.0).round() as u32
    }
}

impl TryFrom<u8> for Effort {
    type Error = &'static str;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<Effort> for u8 {
    fn from(effort: Effort) -> Self {
        effort.0
    }
}

/// A note as stored: trimmed, and none when blank.
pub fn session_note(text: &str) -> Result<Option<String>, &'static str> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > NOTE_LIMIT {
        return Err(NOTE);
    }
    Ok(Some(trimmed.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effort_is_one_to_ten() {
        assert_eq!(Effort::new(0), Err(EFFORT));
        assert_eq!(Effort::new(11), Err(EFFORT));
        assert_eq!(Effort::new(1).unwrap().value(), 1);
        assert_eq!(Effort::new(10).unwrap().value(), 10);
        assert!(serde_json::from_str::<Effort>("0").is_err());
        assert_eq!(serde_json::from_str::<Effort>("7").unwrap().value(), 7);
        assert_eq!(
            serde_json::to_string(&Effort::new(7).unwrap()).unwrap(),
            "7"
        );
    }

    #[test]
    fn efforts_fall_into_bands() {
        let band = |value| Effort::new(value).unwrap().band();
        assert_eq!(band(1), Band::Easy);
        assert_eq!(band(4), Band::Easy);
        assert_eq!(band(5), Band::Moderate);
        assert_eq!(band(6), Band::Moderate);
        assert_eq!(band(7), Band::Hard);
        assert_eq!(band(10), Band::Hard);
    }

    #[test]
    fn load_is_effort_times_minutes() {
        let six = Effort::new(6).unwrap();
        assert_eq!(six.load(3_600), 360);
        assert_eq!(six.load(90), 9);
        assert_eq!(six.load(0), 0);
    }

    #[test]
    fn a_note_is_trimmed_and_blank_is_none() {
        assert_eq!(
            session_note("  heavy legs \n"),
            Ok(Some("heavy legs".into()))
        );
        assert_eq!(session_note("   "), Ok(None));
        assert_eq!(
            session_note(&"x".repeat(NOTE_LIMIT))
                .unwrap()
                .unwrap()
                .len(),
            500
        );
        assert_eq!(session_note(&"x".repeat(NOTE_LIMIT + 1)), Err(NOTE));
    }
}
