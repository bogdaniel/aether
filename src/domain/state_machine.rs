//! Formal state machine for `Cell` lifecycle management.
//!
//! This module implements a formally validated state transition system. The
//! machine enforces two orthogonal layers of correctness:
//!
//! 1. **Structural validity** — only `(from, to)` pairs present in the
//!    canonical transition table are ever permitted.
//! 2. **Authorization** — a subset of structurally valid transitions are
//!    *privileged* and additionally require a non-`None` `authority_id` to be
//!    presented, preventing accidental or unauthorised closures and archival.
//!
//! # State Diagram
//!
//! ```text
//!                   ┌─────────┐
//!             ┌────▶│ Pending │◀─────────────────────┐
//!             │     └────┬────┘                      │
//!             │          │ [assign]             [reopen]†
//!             │          ▼                           │
//!     [cancel]│   ┌────────────┐  [block]    ┌─────────┐
//!             │   │ InProgress │────────────▶│ Blocked │
//!             │   └─────┬──────┘             └────┬────┘
//!             │         │ [complete]         [unblock]│
//!             │         ▼                           │
//!             │   ┌───────────┐◀──────────────────-─┘
//!             └───│ Completed │
//!                 └─────┬─────┘
//!                       │ [close]†
//!                       ▼
//!                  ┌────────┐
//!                  │ Closed │
//!                  └────┬───┘
//!                       │ [archive]†
//!                       ▼
//!                  ┌──────────┐
//!                  │ Archived │  ← terminal
//!                  └──────────┘
//!
//!  † = privileged: requires a non-None authority_id
//! ```

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::domain::errors::DomainError;

/// The complete set of lifecycle states a [`Cell`](super::cell::Cell) may occupy.
///
/// States are ordered conceptually from active (`Pending`) to terminal (`Archived`).
/// The `Archived` state has no outgoing transitions and acts as a sink.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CellState {
    /// The cell has been created; no agent has accepted it yet.
    Pending,
    /// An agent is actively working on the cell.
    InProgress,
    /// Work is temporarily halted waiting on an external dependency.
    Blocked,
    /// The cell's work has been finished successfully.
    Completed,
    /// The cell has been formally closed (privileged transition).
    Closed,
    /// The cell has been moved to long-term cold storage (privileged transition).
    Archived,
}

impl fmt::Display for CellState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CellState::Pending    => f.write_str("Pending"),
            CellState::InProgress => f.write_str("InProgress"),
            CellState::Blocked    => f.write_str("Blocked"),
            CellState::Completed  => f.write_str("Completed"),
            CellState::Closed     => f.write_str("Closed"),
            CellState::Archived   => f.write_str("Archived"),
        }
    }
}

/// A state transition event.
///
/// `authority_id` is an opaque string identifying the agent or system that
/// initiated this transition. It is **required** for privileged transitions
/// (see [`PRIVILEGED_TRANSITIONS`]).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Transition {
    /// The target state to move into.
    pub target: CellState,
    /// Identifier of the authorizing principal, required for privileged transitions.
    pub authority_id: Option<String>,
}

/// Privileged `(from, to)` pairs that additionally require `authority_id`.
///
/// These represent high-impact, partially irreversible operations: closing,
/// archiving, and reopening a completed or blocked cell.
const PRIVILEGED_TRANSITIONS: &[(CellState, CellState)] = &[
    (CellState::Pending,    CellState::Closed),    // cancel
    (CellState::Completed,  CellState::Closed),    // close
    (CellState::Closed,     CellState::Archived),  // archive
    (CellState::Blocked,    CellState::Pending),   // reopen from blocked
    (CellState::Completed,  CellState::Pending),   // reopen from completed
];

/// Builds the canonical, authoritative transition table.
///
/// Every `(from, to)` pair not present here is **structurally impossible**
/// at the domain level, regardless of any runtime authority.
fn build_allowed_transitions() -> HashSet<(CellState, CellState)> {
    [
        // Normal progression
        (CellState::Pending,    CellState::InProgress),
        (CellState::InProgress, CellState::Completed),
        (CellState::InProgress, CellState::Blocked),
        (CellState::InProgress, CellState::Pending),   // unassign
        (CellState::Blocked,    CellState::InProgress), // unblock
        // Privileged paths
        (CellState::Pending,    CellState::Closed),    // cancel (privileged)
        (CellState::Blocked,    CellState::Pending),   // reopen (privileged)
        (CellState::Completed,  CellState::Pending),   // reopen (privileged)
        (CellState::Completed,  CellState::Closed),    // close (privileged)
        (CellState::Closed,     CellState::Archived),  // archive (privileged)
    ]
    .into_iter()
    .collect()
}

/// A formally validated state machine for the `Cell` lifecycle.
///
/// `StateMachineValidator` is the single source of truth for what transitions
/// are permissible. It is intentionally stateless — it validates a proposed
/// transition given an externally supplied current state, so it can be shared
/// across threads via `Arc` without a mutex.
///
/// # Examples
///
/// ```
/// use aether::domain::state_machine::{CellState, StateMachineValidator, Transition};
/// use uuid::Uuid;
///
/// let validator = StateMachineValidator::new();
/// let cell_id = Uuid::new_v4();
///
/// // Valid, non-privileged transition
/// let t = Transition { target: CellState::InProgress, authority_id: None };
/// assert!(validator.validate(cell_id, CellState::Pending, &t).is_ok());
///
/// // Invalid transition — rejected at the domain boundary
/// let t_bad = Transition { target: CellState::InProgress, authority_id: None };
/// assert!(validator.validate(cell_id, CellState::Closed, &t_bad).is_err());
///
/// // Privileged transition without authority — rejected
/// let t_priv = Transition { target: CellState::Closed, authority_id: None };
/// assert!(validator.validate(cell_id, CellState::Completed, &t_priv).is_err());
/// ```
#[derive(Debug)]
pub struct StateMachineValidator {
    allowed:    HashSet<(CellState, CellState)>,
    privileged: HashSet<(CellState, CellState)>,
}

impl Default for StateMachineValidator {
    fn default() -> Self {
        Self::new()
    }
}

impl StateMachineValidator {
    /// Constructs a validator pre-loaded with the canonical transition tables.
    pub fn new() -> Self {
        Self {
            allowed:    build_allowed_transitions(),
            privileged: PRIVILEGED_TRANSITIONS.iter().copied().collect(),
        }
    }

    /// Validates a proposed transition for `cell_id` from `current` state.
    ///
    /// # Errors
    ///
    /// - [`DomainError::InvalidTransition`] — `(current, target)` is not in the
    ///   allowed table.
    /// - [`DomainError::UnauthorizedTransition`] — the pair is allowed but
    ///   privileged, and `transition.authority_id` is `None`.
    #[tracing::instrument(
        name = "state_machine.validate",
        skip(self),
        fields(
            cell.id         = %cell_id,
            transition.from = %current,
            transition.to   = %transition.target,
        )
    )]
    pub fn validate(
        &self,
        cell_id: uuid::Uuid,
        current: CellState,
        transition: &Transition,
    ) -> Result<(), DomainError> {
        let pair = (current, transition.target);

        if !self.allowed.contains(&pair) {
            tracing::warn!(
                cell.id = %cell_id,
                "rejected invalid state transition: {} -> {}",
                current,
                transition.target
            );
            return Err(DomainError::InvalidTransition {
                from: current,
                to: transition.target,
                cell_id,
            });
        }

        if self.privileged.contains(&pair) && transition.authority_id.is_none() {
            tracing::warn!(
                cell.id = %cell_id,
                "rejected privileged transition without authority: {} -> {}",
                current,
                transition.target
            );
            return Err(DomainError::UnauthorizedTransition {
                from: current,
                to: transition.target,
            });
        }

        tracing::info!(
            cell.id    = %cell_id,
            authority  = ?transition.authority_id,
            "state transition validated: {} -> {}",
            current,
            transition.target
        );
        Ok(())
    }

    /// Returns all structurally valid successor states from `from`.
    ///
    /// The returned list is unordered and may include privileged successors.
    /// Callers that need to drive a UI or model check can enumerate this set.
    pub fn successors(&self, from: CellState) -> Vec<CellState> {
        self.allowed
            .iter()
            .filter(|(f, _)| *f == from)
            .map(|(_, t)| *t)
            .collect()
    }

    /// Returns `true` if the `(from, to)` transition requires an `authority_id`.
    pub fn is_privileged(&self, from: CellState, to: CellState) -> bool {
        self.privileged.contains(&(from, to))
    }

    /// Returns `true` if `from` has no outgoing transitions (i.e., is a terminal state).
    pub fn is_terminal(&self, from: CellState) -> bool {
        self.successors(from).is_empty()
    }
}

// ── Unit Tests ─────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn v() -> StateMachineValidator { StateMachineValidator::new() }
    fn id() -> Uuid { Uuid::new_v4() }

    // ── Valid non-privileged transitions ─────────────────────────────────────

    #[test]
    fn pending_to_in_progress() {
        let t = Transition { target: CellState::InProgress, authority_id: None };
        assert!(v().validate(id(), CellState::Pending, &t).is_ok());
    }

    #[test]
    fn in_progress_to_completed() {
        let t = Transition { target: CellState::Completed, authority_id: None };
        assert!(v().validate(id(), CellState::InProgress, &t).is_ok());
    }

    #[test]
    fn in_progress_to_blocked() {
        let t = Transition { target: CellState::Blocked, authority_id: None };
        assert!(v().validate(id(), CellState::InProgress, &t).is_ok());
    }

    #[test]
    fn blocked_to_in_progress() {
        let t = Transition { target: CellState::InProgress, authority_id: None };
        assert!(v().validate(id(), CellState::Blocked, &t).is_ok());
    }

    #[test]
    fn in_progress_to_pending_unassign() {
        let t = Transition { target: CellState::Pending, authority_id: None };
        assert!(v().validate(id(), CellState::InProgress, &t).is_ok());
    }

    // ── Privileged transitions ────────────────────────────────────────────────

    #[test]
    fn completed_to_closed_requires_authority() {
        let no_auth = Transition { target: CellState::Closed, authority_id: None };
        assert!(matches!(
            v().validate(id(), CellState::Completed, &no_auth),
            Err(DomainError::UnauthorizedTransition { .. })
        ));

        let with_auth = Transition {
            target: CellState::Closed,
            authority_id: Some("agent:supervisor-001".into()),
        };
        assert!(v().validate(id(), CellState::Completed, &with_auth).is_ok());
    }

    #[test]
    fn closed_to_archived_requires_authority() {
        let no_auth = Transition { target: CellState::Archived, authority_id: None };
        assert!(matches!(
            v().validate(id(), CellState::Closed, &no_auth),
            Err(DomainError::UnauthorizedTransition { .. })
        ));

        let with_auth = Transition {
            target: CellState::Archived,
            authority_id: Some("service:archivist".into()),
        };
        assert!(v().validate(id(), CellState::Closed, &with_auth).is_ok());
    }

    #[test]
    fn blocked_reopen_to_pending_requires_authority() {
        let no_auth = Transition { target: CellState::Pending, authority_id: None };
        assert!(matches!(
            v().validate(id(), CellState::Blocked, &no_auth),
            Err(DomainError::UnauthorizedTransition { .. })
        ));
    }

    // ── Invalid transitions ───────────────────────────────────────────────────

    #[test]
    fn closed_to_in_progress_is_rejected() {
        let t = Transition { target: CellState::InProgress, authority_id: Some("root".into()) };
        assert!(matches!(
            v().validate(id(), CellState::Closed, &t),
            Err(DomainError::InvalidTransition { .. })
        ));
    }

    #[test]
    fn pending_to_archived_is_rejected() {
        let t = Transition { target: CellState::Archived, authority_id: Some("root".into()) };
        assert!(matches!(
            v().validate(id(), CellState::Pending, &t),
            Err(DomainError::InvalidTransition { .. })
        ));
    }

    #[test]
    fn archived_is_terminal() {
        assert!(v().is_terminal(CellState::Archived));
    }

    #[test]
    fn archived_rejects_all_targets() {
        for target in [
            CellState::Pending,
            CellState::InProgress,
            CellState::Blocked,
            CellState::Completed,
            CellState::Closed,
        ] {
            let t = Transition { target, authority_id: Some("root".into()) };
            assert!(
                matches!(
                    v().validate(id(), CellState::Archived, &t),
                    Err(DomainError::InvalidTransition { .. })
                ),
                "expected Archived -> {target:?} to be rejected"
            );
        }
    }

    // ── Query helpers ─────────────────────────────────────────────────────────

    #[test]
    fn successors_from_pending() {
        let mut s = v().successors(CellState::Pending);
        s.sort_by_key(|x| format!("{x:?}"));
        assert!(s.contains(&CellState::InProgress));
        assert!(s.contains(&CellState::Closed));
        assert!(!s.contains(&CellState::Archived));
    }

    #[test]
    fn archived_has_no_successors() {
        assert!(v().successors(CellState::Archived).is_empty());
    }

    #[test]
    fn is_privileged_reflects_table() {
        assert!(v().is_privileged(CellState::Completed, CellState::Closed));
        assert!(!v().is_privileged(CellState::Pending, CellState::InProgress));
    }
}
