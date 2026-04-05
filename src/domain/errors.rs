//! Typed domain errors for the Aether state orchestration engine.
//!
//! All errors in the domain layer are expressed through [`DomainError`], which
//! is intended to be constructed by domain operations and surfaced — without
//! modification — to the application layer. The application layer may then wrap
//! or convert these via `anyhow::Error` for cross-cutting concerns.

use thiserror::Error;
use uuid::Uuid;

use crate::domain::state_machine::CellState;

/// The canonical error type for all domain-layer failures.
#[derive(Debug, Error)]
pub enum DomainError {
    /// The requested `(from, to)` state transition is not in the allowed
    /// transition table and is therefore structurally impossible.
    #[error(
        "invalid transition from `{from}` to `{to}` for cell `{cell_id}` \
         — this pair is not in the allowed transition table"
    )]
    InvalidTransition {
        from: CellState,
        to: CellState,
        cell_id: Uuid,
    },

    /// The transition is structurally valid but requires an `authority_id`
    /// (e.g., a supervisor or archival service) that was not supplied.
    #[error(
        "transition from `{from}` to `{to}` is a privileged operation \
         and requires a cryptographic authority_id"
    )]
    UnauthorizedTransition { from: CellState, to: CellState },

    /// No cell exists in the store for the given content hash.
    #[error("cell with content hash `{0}` not found in the store")]
    CellNotFound(String),

    /// The stored content hash does not match the recomputed value, indicating
    /// data corruption or tampering.
    #[error(
        "content hash mismatch for cell: expected `{expected}`, recomputed `{actual}` \
         — the cell record may be corrupt"
    )]
    HashMismatch { expected: String, actual: String },

    /// The cell's content is malformed and cannot be deserialized.
    #[error("cell content is invalid: {0}")]
    InvalidContent(String),

    /// A fundamental domain invariant has been violated. This should be treated
    /// as a bug in the state machine implementation.
    #[error("domain invariant violated: {0}")]
    InvariantViolation(String),
}
