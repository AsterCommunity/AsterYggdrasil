//! Invariants over every state × event pair of the report state machine.

use super::{Decision, Effect, Event, Refusal, State, next};
use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureReportStatus;

const STATES: [State; 4] = [
    State::Absent,
    State::Pending,
    State::Accepted,
    State::Rejected,
];
const EVENTS: [Event; 4] = [Event::File, Event::Accept, Event::Reject, Event::Inherit];

#[test]
fn every_state_and_event_pair_is_decided_by_next() {
    for state in STATES {
        for event in EVENTS {
            match next(state, event) {
                Decision::Next(transition) => {
                    assert!(transition.state.status().is_some(), "{state:?} {event:?}");
                    assert!(!transition.effects.is_empty(), "{state:?} {event:?}");
                }
                Decision::Refused(refusal) => assert!(
                    matches!(refusal, Refusal::Exists | Refusal::NotPending),
                    "{state:?} {event:?}"
                ),
            }
        }
    }
}

#[test]
fn filing_is_only_possible_when_absent() {
    assert_eq!(
        next(State::Absent, Event::File),
        Decision::Next(super::Transition {
            state: State::Pending,
            effects: vec![Effect::Insert],
        })
    );
    for state in [State::Pending, State::Accepted, State::Rejected] {
        assert_eq!(
            next(state, Event::File),
            Decision::Refused(Refusal::Exists),
            "{state:?}"
        );
    }
}

#[test]
fn pending_report_decisions_land_in_terminal_states() {
    assert_eq!(
        next(State::Pending, Event::Accept),
        Decision::Next(super::Transition {
            state: State::Accepted,
            effects: vec![Effect::RecordDecision],
        })
    );
    assert_eq!(
        next(State::Pending, Event::Reject),
        Decision::Next(super::Transition {
            state: State::Rejected,
            effects: vec![Effect::RecordDecision],
        })
    );
}

#[test]
fn only_pending_reports_follow_reuploaded_content() {
    assert_eq!(
        next(State::Pending, Event::Inherit),
        Decision::Next(super::Transition {
            state: State::Pending,
            effects: vec![Effect::RebindContent],
        })
    );
    for state in [State::Absent, State::Accepted, State::Rejected] {
        assert_eq!(
            next(state, Event::Inherit),
            Decision::Refused(Refusal::NotPending),
            "{state:?}"
        );
    }
}

#[test]
fn resolved_reports_never_change_state_again() {
    for state in [State::Accepted, State::Rejected] {
        for event in [Event::Accept, Event::Reject, Event::Inherit] {
            assert_eq!(
                next(state, event),
                Decision::Refused(Refusal::NotPending),
                "{state:?} {event:?}"
            );
        }
    }
}

#[test]
fn absent_report_cannot_be_decided_or_inherited() {
    for event in [Event::Accept, Event::Reject, Event::Inherit] {
        assert_eq!(
            next(State::Absent, event),
            Decision::Refused(Refusal::NotPending),
            "{event:?}"
        );
    }
}

#[test]
fn status_round_trips_through_state() {
    for status in [
        MinecraftTextureReportStatus::Pending,
        MinecraftTextureReportStatus::Accepted,
        MinecraftTextureReportStatus::Rejected,
    ] {
        let state = State::from_status(status);
        assert_eq!(state.status(), Some(status));
        assert!(!state.as_str().is_empty());
    }
    assert_eq!(State::Absent.status(), None);
}
