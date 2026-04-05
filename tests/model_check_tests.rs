//! Formal model checking of the `Cell` state machine via `stateright`.
//!
//! `stateright` performs exhaustive BFS over the reachable state space, proving
//! (or disproving) temporal properties. This test suite verifies that:
//!
//! 1. **`Archived` is a true sink** — no transition leaves that state.
//! 2. **All reachable states are expected** — BFS from `Pending` cannot reach
//!    an undocumented state.
//! 3. **The transition graph has no isolated nodes** — every non-terminal state
//!    has at least one successor.
//!
//! These checks complement the unit tests in `state_machine.rs` by exhaustively
//! exploring all state combinations rather than only a curated subset.

use aether::domain::state_machine::{CellState, StateMachineValidator};
use stateright::{Checker, Model, Property};

// ── Model definition ──────────────────────────────────────────────────────────

/// A `stateright` model wrapping the Aether state machine.
///
/// State = current `CellState`. Action = target `CellState` (non-privileged
/// transitions only, since this model checks structural reachability).
#[derive(Clone, Debug, Default, Hash)]
struct CellStateMachineModel;

impl Model for CellStateMachineModel {
    type State  = CellState;
    /// An action is simply the target state we transition into.
    type Action = CellState;

    fn init_states(&self) -> Vec<Self::State> {
        vec![CellState::Pending]
    }

    fn actions(&self, state: &Self::State, actions: &mut Vec<Self::Action>) {
        // Enumerate structurally allowed successors (ignoring auth requirements
        // for the purpose of reachability analysis — auth is a runtime concern).
        let v = StateMachineValidator::new();
        actions.extend(v.successors(*state));
    }

    fn next_state(&self, _last: &Self::State, action: Self::Action) -> Option<Self::State> {
        Some(action)
    }

    fn properties(&self) -> Vec<Property<Self>> {
        vec![
            // P1: Archived has no outgoing transitions.
            Property::<Self>::always("archived_is_terminal", |model, state| {
                if *state == CellState::Archived {
                    let mut actions = Vec::new();
                    model.actions(state, &mut actions);
                    actions.is_empty()
                } else {
                    true
                }
            }),

            // P2: Every reachable state is in the documented set.
            Property::<Self>::always("only_known_states_reachable", |_, state| {
                matches!(
                    state,
                    CellState::Pending
                        | CellState::InProgress
                        | CellState::Blocked
                        | CellState::Completed
                        | CellState::Closed
                        | CellState::Archived
                )
            }),

            // P3: Every non-terminal state has at least one successor.
            Property::<Self>::always("non_terminal_has_successor", |model, state| {
                if *state == CellState::Archived {
                    return true; // terminal is allowed to have zero successors
                }
                let mut actions = Vec::new();
                model.actions(state, &mut actions);
                !actions.is_empty()
            }),
        ]
    }
}

// ── Test runner ───────────────────────────────────────────────────────────────

/// Exhaustively checks all three temporal properties via BFS model checking.
///
/// The state space is tiny (6 states), so this completes in microseconds even
/// without parallelism.
#[test]
fn model_check_state_machine_properties() {
    CellStateMachineModel
        .checker()
        .threads(2)
        .spawn_bfs()
        .join()
        .assert_properties();
}
