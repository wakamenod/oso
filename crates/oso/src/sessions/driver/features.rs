//! What a session's driver can do beside its turns, and what a command says when it cannot (ADR
//! 0341, section 3).
//!
//! Must not depend on: a driver's own types, threads or the UI; plain data and words.
//!
//! - A command whose feature is missing refuses with [`refusal`]'s words, and nothing of the feature
//!   is drawn. oso emulates none.
//! - But for one: a deny in the person's words. A driver that has none is denied without them, and
//!   the words go as the next message, so it is no [`Feature`] that refuses.

/// What a command may need of a driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    /// A question beside the conversation (ADR 0239).
    SideQuestions,
    /// A message taken while a turn runs.
    Steer,
    /// How much of the plan's limits is used (ADR 0208).
    UsageLimits,
    /// A prompt suggested once a turn ended (ADR 0170).
    Suggestions,
    /// The session followed from claude.ai (ADR 0181).
    RemoteControl,
    /// A plan the person approves before it is carried out.
    PlanApproval,
    /// The conversation copied under a new id.
    Fork,
    /// The conversation gone on with in the agent's own interface, in a terminal.
    Terminal,
    /// Messages from other sessions (ADR 0200).
    PeerMessages,
}

impl Feature {
    /// What a driver without it does, after its name.
    fn missing(self) -> &'static str {
        match self {
            Self::SideQuestions => "has no side questions",
            Self::Steer => "takes no message during a turn",
            Self::UsageLimits => "does not say its usage limits",
            Self::Suggestions => "suggests no prompts",
            Self::RemoteControl => "has no Remote Control",
            Self::PlanApproval => "has no plans to approve",
            Self::Fork => "cannot copy a session",
            Self::Terminal => "cannot switch a session to a terminal",
            Self::PeerMessages => "takes no messages from other sessions",
        }
    }
}

/// What a driver can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Features {
    /// The driver, as the person is told of it.
    pub name: &'static str,
    pub has: &'static [Feature],
    /// Whether a deny may say why in the person's words.
    pub deny_words: bool,
}

/// What Claude Code can do: all of it.
pub const CLAUDE: Features = Features {
    name: "Claude Code",
    has: &[
        Feature::SideQuestions,
        Feature::Steer,
        Feature::UsageLimits,
        Feature::Suggestions,
        Feature::RemoteControl,
        Feature::PlanApproval,
        Feature::Fork,
        Feature::Terminal,
        Feature::PeerMessages,
    ],
    deny_words: true,
};

/// What opencode can do of these: nothing yet (ADR 0341, step 6).
pub const OPENCODE: Features = Features {
    name: "opencode",
    has: &[],
    deny_words: false,
};

/// Why a command that needs `feature` is refused to a session whose driver can do `features`;
/// `None` if it is not.
pub fn refusal(features: &Features, feature: Feature) -> Option<String> {
    (!features.has.contains(&feature)).then(|| format!("{} {}", features.name, feature.missing()))
}

#[cfg(test)]
mod tests {
    use super::super::Driver;
    use super::{Feature, Features, refusal};

    /// Every feature, and what a driver called `opencode` without it says: the author's words
    /// (2026-12-23).
    const WORDS: [(Feature, &str); 9] = [
        (Feature::SideQuestions, "opencode has no side questions"),
        (Feature::Steer, "opencode takes no message during a turn"),
        (
            Feature::UsageLimits,
            "opencode does not say its usage limits",
        ),
        (Feature::Suggestions, "opencode suggests no prompts"),
        (Feature::RemoteControl, "opencode has no Remote Control"),
        (Feature::PlanApproval, "opencode has no plans to approve"),
        (Feature::Fork, "opencode cannot copy a session"),
        (
            Feature::Terminal,
            "opencode cannot switch a session to a terminal",
        ),
        (
            Feature::PeerMessages,
            "opencode takes no messages from other sessions",
        ),
    ];

    /// A made-up driver that can do only `has`.
    const fn only(has: &'static [Feature]) -> Features {
        Features {
            name: "opencode",
            has,
            deny_words: false,
        }
    }

    #[test]
    fn a_driver_that_can_do_nothing_refuses_each_in_its_words() {
        for (feature, words) in WORDS {
            assert_eq!(refusal(&only(&[]), feature).as_deref(), Some(words));
            let opencode = Driver::Opencode.features();
            assert_eq!(refusal(opencode, feature).as_deref(), Some(words));
        }
    }

    #[test]
    fn claude_refuses_nothing() {
        let claude = Driver::Claude.features();
        for (feature, _) in WORDS {
            assert_eq!(refusal(claude, feature), None);
        }
        assert_eq!(claude.has.len(), WORDS.len(), "each is in the words above");
        assert!(claude.deny_words);
    }

    #[test]
    fn a_driver_refuses_only_what_it_lacks() {
        let one = only(&[Feature::Fork]);
        for (feature, _) in WORDS {
            assert_eq!(refusal(&one, feature).is_none(), feature == Feature::Fork);
        }
    }
}
