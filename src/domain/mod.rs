//! The domain layer: core entities, value objects, and business invariants.
//!
//! This layer is intentionally free of I/O, async runtime primitives, and
//! framework dependencies. All business logic and invariants live here, making
//! them independently testable and formally verifiable.
//!
//! ## Modules
//!
//! | Module | Contents |
//! |---|---|
//! | [`cell`] | The `Cell` entity and `Priority` value object |
//! | [`state_machine`] | `CellState`, `Transition`, `StateMachineValidator` |
//! | [`errors`] | `DomainError` — the canonical domain error type |

pub mod cell;
pub mod errors;
pub mod state_machine;
