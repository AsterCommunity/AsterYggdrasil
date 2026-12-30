//! Public texture report lifecycle as one explicit state machine: the report's
//! [`State`], the [`Event`]s that change it, and the only transition function,
//! [`next`]. Pure: the report services lock/read the row, ask [`next`] and
//! apply the returned [`Effect`]s; none decides a report transition with an
//! `if` on the stored status.
//!
//! | Event | From → to | Effects | Refused |
//! | --- | --- | --- | --- |
//! | `File` | `Absent` → `Pending` | `Insert` | `Exists` |
//! | `Accept` | `Pending` → `Accepted` | `RecordDecision` | `Exists`, `NotPending` |
//! | `Reject` | `Pending` → `Rejected` | `RecordDecision` | `Exists`, `NotPending` |
//! | `Inherit` | `Pending` → `Pending` (re-targets content) | `RebindContent` | `Exists`, `NotPending` |

use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureReportStatus;

#[cfg(test)]
mod tests;

/// A report's lifecycle state. Every stored status maps to one state;
/// `Absent` means no report row exists yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    /// No report has been filed for this reporter and content.
    Absent,
    /// Filed and waiting for an administrator's decision.
    Pending,
    /// Upheld: the reported content was ruled violating/actionable.
    Accepted,
    /// Dismissed: the reported content stays as it is.
    Rejected,
}

impl State {
    /// The lifecycle state of a stored report status.
    #[must_use]
    pub const fn from_status(status: MinecraftTextureReportStatus) -> Self {
        match status {
            MinecraftTextureReportStatus::Pending => Self::Pending,
            MinecraftTextureReportStatus::Accepted => Self::Accepted,
            MinecraftTextureReportStatus::Rejected => Self::Rejected,
        }
    }

    /// The stored report status this state writes, or `None` for [`State::Absent`].
    #[must_use]
    pub const fn status(self) -> Option<MinecraftTextureReportStatus> {
        match self {
            Self::Absent => None,
            Self::Pending => Some(MinecraftTextureReportStatus::Pending),
            Self::Accepted => Some(MinecraftTextureReportStatus::Accepted),
            Self::Rejected => Some(MinecraftTextureReportStatus::Rejected),
        }
    }

    /// Stable snake_case name for logs and diagnostics.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::Pending => "pending",
            Self::Accepted => "accepted",
            Self::Rejected => "rejected",
        }
    }
}

/// What happens to a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// A signed-in user files a new report against published content.
    File,
    /// An administrator upholds the report (directly or via round unpublish).
    Accept,
    /// An administrator dismisses the report.
    Reject,
    /// The reported content reappears (re-upload or library resubmission):
    /// unresolved reports follow the content instead of starting clean.
    Inherit,
}

/// What the executor writes or does after a transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Insert a new pending report row with its content snapshot.
    Insert,
    /// Record the handling decision, handler and timestamp on the row.
    RecordDecision,
    /// Point the pending report at the content's new texture/round target.
    RebindContent,
}

/// A decided transition: the resulting state and the effects to apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transition {
    /// The report's state after the event.
    pub state: State,
    /// What the executor applies, in order.
    pub effects: Vec<Effect>,
}

/// Why an event does not change the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// A report already exists for this reporter and content.
    Exists,
    /// Only a pending report can be accepted, rejected, or inherited.
    NotPending,
}

/// What `next` decides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// The event happens: the new state and its effects.
    Next(Transition),
    /// The event does not happen, for the stated reason.
    Refused(Refusal),
}

/// What `event` does to a report in `state`. Pure: no clock, no database.
/// Every pair of `State` × `Event` is decided here; there is no second copy
/// of the table.
#[must_use]
pub fn next(state: State, event: Event) -> Decision {
    match (state, event) {
        (State::Absent, Event::File) => Decision::Next(Transition {
            state: State::Pending,
            effects: vec![Effect::Insert],
        }),
        (State::Pending, Event::Accept) => Decision::Next(Transition {
            state: State::Accepted,
            effects: vec![Effect::RecordDecision],
        }),
        (State::Pending, Event::Reject) => Decision::Next(Transition {
            state: State::Rejected,
            effects: vec![Effect::RecordDecision],
        }),
        (State::Pending, Event::Inherit) => Decision::Next(Transition {
            state: State::Pending,
            effects: vec![Effect::RebindContent],
        }),
        (State::Pending | State::Accepted | State::Rejected, Event::File) => {
            Decision::Refused(Refusal::Exists)
        }
        (
            State::Absent | State::Accepted | State::Rejected,
            Event::Accept | Event::Reject | Event::Inherit,
        ) => Decision::Refused(Refusal::NotPending),
    }
}
