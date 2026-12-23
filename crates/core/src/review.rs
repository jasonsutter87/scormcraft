//! Review vocabulary shared by the server and the studio: where a slide is
//! in the approval flow, and the few reactions a comment can get.
//!
//! None of this lives in a course document. It is kept beside the course by
//! the server, so it never reaches an export.

use serde::{Deserialize, Serialize};

/// Where one slide is in review. A slide nobody has touched is a draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalStatus {
    #[default]
    Draft,
    InReview,
    Approved,
    ChangesRequested,
}

impl ApprovalStatus {
    pub const ALL: [ApprovalStatus; 4] =
        [ApprovalStatus::Draft, ApprovalStatus::InReview, ApprovalStatus::Approved, ApprovalStatus::ChangesRequested];

    /// The name stored and sent over the API; permanent.
    pub fn as_str(self) -> &'static str {
        match self {
            ApprovalStatus::Draft => "draft",
            ApprovalStatus::InReview => "in_review",
            ApprovalStatus::Approved => "approved",
            ApprovalStatus::ChangesRequested => "changes_requested",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.as_str() == s)
    }
}

/// How a person can react to a comment. A fixed set, so a reaction is never
/// free text; the studio decides how each one looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reaction {
    ThumbsUp,
    ThumbsDown,
    Heart,
    Celebrate,
    Eyes,
    Question,
}

impl Reaction {
    pub const ALL: [Reaction; 6] =
        [Reaction::ThumbsUp, Reaction::ThumbsDown, Reaction::Heart, Reaction::Celebrate, Reaction::Eyes, Reaction::Question];

    /// The name stored and sent over the API; permanent.
    pub fn as_str(self) -> &'static str {
        match self {
            Reaction::ThumbsUp => "thumbs_up",
            Reaction::ThumbsDown => "thumbs_down",
            Reaction::Heart => "heart",
            Reaction::Celebrate => "celebrate",
            Reaction::Eyes => "eyes",
            Reaction::Question => "question",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.as_str() == s)
    }

    /// The character shown for it.
    pub fn symbol(self) -> &'static str {
        match self {
            Reaction::ThumbsUp => "\u{1F44D}",
            Reaction::ThumbsDown => "\u{1F44E}",
            Reaction::Heart => "\u{2764}\u{FE0F}",
            Reaction::Celebrate => "\u{1F389}",
            Reaction::Eyes => "\u{1F440}",
            Reaction::Question => "\u{2753}",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip_and_match_serde() {
        for a in ApprovalStatus::ALL {
            assert_eq!(ApprovalStatus::parse(a.as_str()), Some(a));
            assert_eq!(serde_json::to_string(&a).unwrap(), format!("\"{}\"", a.as_str()));
        }
        for r in Reaction::ALL {
            assert_eq!(Reaction::parse(r.as_str()), Some(r));
            assert_eq!(serde_json::to_string(&r).unwrap(), format!("\"{}\"", r.as_str()));
        }
        assert_eq!(ApprovalStatus::parse("nope"), None);
        assert_eq!(Reaction::parse("<b>"), None);
    }
}
