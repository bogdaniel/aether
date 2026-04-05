//! Integration tests: Cell state machine lifecycle scenarios.
//!
//! These tests exercise the full `domain` layer without any infrastructure
//! involvement, verifying that all documented lifecycle paths work correctly
//! and that all documented invalid paths are rejected.

use aether::domain::cell::{Cell, Priority};
use aether::domain::errors::DomainError;
use aether::domain::state_machine::{CellState, StateMachineValidator, Transition};

fn validator() -> StateMachineValidator {
    StateMachineValidator::new()
}

fn cell() -> Cell {
    Cell::new(
        "Integration test cell".to_string(),
        "Used for lifecycle integration testing".to_string(),
        vec!["test".to_string()],
        Priority::Normal,
    )
}

fn auth() -> Option<String> {
    Some("agent:supervisor-001".to_string())
}

// ── Happy-path lifecycle ──────────────────────────────────────────────────────

#[test]
fn full_lifecycle_pending_to_archived() {
    let v = validator();
    let mut c = cell();

    // Pending → InProgress
    c.apply_transition(Transition { target: CellState::InProgress, authority_id: None }, &v).unwrap();
    assert_eq!(c.state(), CellState::InProgress);

    // InProgress → Completed
    c.apply_transition(Transition { target: CellState::Completed, authority_id: None }, &v).unwrap();
    assert_eq!(c.state(), CellState::Completed);

    // Completed → Closed (privileged)
    c.apply_transition(Transition { target: CellState::Closed, authority_id: auth() }, &v).unwrap();
    assert_eq!(c.state(), CellState::Closed);

    // Closed → Archived (privileged)
    c.apply_transition(Transition { target: CellState::Archived, authority_id: auth() }, &v).unwrap();
    assert_eq!(c.state(), CellState::Archived);
}

#[test]
fn blocking_and_recovery_lifecycle() {
    let v = validator();
    let mut c = cell();

    c.apply_transition(Transition { target: CellState::InProgress, authority_id: None }, &v).unwrap();
    c.apply_transition(Transition { target: CellState::Blocked, authority_id: None }, &v).unwrap();
    assert_eq!(c.state(), CellState::Blocked);

    // Unblock
    c.apply_transition(Transition { target: CellState::InProgress, authority_id: None }, &v).unwrap();
    assert_eq!(c.state(), CellState::InProgress);

    // Complete
    c.apply_transition(Transition { target: CellState::Completed, authority_id: None }, &v).unwrap();
    assert_eq!(c.state(), CellState::Completed);
}

#[test]
fn cancel_from_pending_requires_authority() {
    let v = validator();
    let mut c = cell();

    // Cancel without authority
    let err = c.apply_transition(
        Transition { target: CellState::Closed, authority_id: None },
        &v,
    ).unwrap_err();
    assert!(matches!(err, DomainError::UnauthorizedTransition { .. }));
    assert_eq!(c.state(), CellState::Pending);

    // Cancel with authority
    c.apply_transition(
        Transition { target: CellState::Closed, authority_id: auth() },
        &v,
    ).unwrap();
    assert_eq!(c.state(), CellState::Closed);
}

#[test]
fn reopen_blocked_cell_requires_authority() {
    let v = validator();
    let mut c = cell();

    c.apply_transition(Transition { target: CellState::InProgress, authority_id: None }, &v).unwrap();
    c.apply_transition(Transition { target: CellState::Blocked, authority_id: None }, &v).unwrap();

    let err = c.apply_transition(
        Transition { target: CellState::Pending, authority_id: None },
        &v,
    ).unwrap_err();
    assert!(matches!(err, DomainError::UnauthorizedTransition { .. }));

    c.apply_transition(
        Transition { target: CellState::Pending, authority_id: auth() },
        &v,
    ).unwrap();
    assert_eq!(c.state(), CellState::Pending);
}

#[test]
fn reopen_completed_cell_requires_authority() {
    let v = validator();
    let mut c = cell();

    c.apply_transition(Transition { target: CellState::InProgress, authority_id: None }, &v).unwrap();
    c.apply_transition(Transition { target: CellState::Completed, authority_id: None }, &v).unwrap();

    let err = c.apply_transition(
        Transition { target: CellState::Pending, authority_id: None },
        &v,
    ).unwrap_err();
    assert!(matches!(err, DomainError::UnauthorizedTransition { .. }));

    c.apply_transition(
        Transition { target: CellState::Pending, authority_id: auth() },
        &v,
    ).unwrap();
    assert_eq!(c.state(), CellState::Pending);
}

// ── Invalid transitions ───────────────────────────────────────────────────────

#[test]
fn closed_to_in_progress_is_impossible() {
    let v = validator();
    let mut c = cell();

    // Advance to Closed
    c.apply_transition(Transition { target: CellState::InProgress, authority_id: None }, &v).unwrap();
    c.apply_transition(Transition { target: CellState::Completed, authority_id: None }, &v).unwrap();
    c.apply_transition(Transition { target: CellState::Closed, authority_id: auth() }, &v).unwrap();

    let err = c.apply_transition(
        Transition { target: CellState::InProgress, authority_id: auth() },
        &v,
    ).unwrap_err();
    assert!(matches!(err, DomainError::InvalidTransition { .. }));
    assert_eq!(c.state(), CellState::Closed, "state must not change on error");
}

#[test]
fn archived_is_a_true_terminal_state() {
    let v = validator();
    let mut c = cell();

    // Advance to Archived
    c.apply_transition(Transition { target: CellState::InProgress, authority_id: None }, &v).unwrap();
    c.apply_transition(Transition { target: CellState::Completed, authority_id: None }, &v).unwrap();
    c.apply_transition(Transition { target: CellState::Closed, authority_id: auth() }, &v).unwrap();
    c.apply_transition(Transition { target: CellState::Archived, authority_id: auth() }, &v).unwrap();

    for target in [
        CellState::Pending,
        CellState::InProgress,
        CellState::Blocked,
        CellState::Completed,
        CellState::Closed,
    ] {
        let err = c.apply_transition(
            Transition { target, authority_id: auth() },
            &v,
        ).unwrap_err();
        assert!(
            matches!(err, DomainError::InvalidTransition { .. }),
            "Archived → {target:?} should be InvalidTransition, got {err:?}"
        );
    }
}

#[test]
fn pending_to_completed_is_impossible() {
    let v = validator();
    let mut c = cell();

    let err = c.apply_transition(
        Transition { target: CellState::Completed, authority_id: auth() },
        &v,
    ).unwrap_err();
    assert!(matches!(err, DomainError::InvalidTransition { .. }));
    assert_eq!(c.state(), CellState::Pending);
}

// ── Content addressing ────────────────────────────────────────────────────────

#[test]
fn content_hash_stable_across_state_transitions() {
    let v = validator();
    let mut c = cell();
    let original_hash = c.content_hash().to_string();

    c.apply_transition(Transition { target: CellState::InProgress, authority_id: None }, &v).unwrap();
    c.apply_transition(Transition { target: CellState::Completed, authority_id: None }, &v).unwrap();

    // State changes must not affect the content hash
    assert_eq!(c.content_hash(), original_hash);
}

#[test]
fn integrity_check_passes_after_transitions() {
    let v = validator();
    let mut c = cell();
    c.apply_transition(Transition { target: CellState::InProgress, authority_id: None }, &v).unwrap();
    assert!(c.verify_integrity().is_ok());
}
