//! The `Orchestrator`: application-layer use-case coordinator for Cell lifecycle.
//!
//! The `Orchestrator` is the single authoritative entry-point for all Cell
//! operations exposed to the CLI and integration tests. It composes domain
//! logic (state machine validation) with infrastructure (JSONL persistence)
//! into higher-level, transaction-scoped use cases.
//!
//! ## Read-Modify-Write Discipline
//!
//! All mutating operations follow a strict **read → validate → write** cycle:
//! the cell is re-read from the store before any mutation to ensure that
//! in-memory state reflects the persisted truth. This avoids stale-cache
//! anomalies in environments where multiple workers share the same store.

use std::sync::Arc;

use anyhow::{anyhow, Result};

use crate::domain::cell::{Cell, Priority};
use crate::domain::errors::DomainError;
use crate::domain::state_machine::{CellState, StateMachineValidator, Transition};
use crate::infrastructure::storage::CellStore;

/// Central coordinator for all `Cell` lifecycle use cases.
///
/// `Orchestrator` is cheap to clone — it holds an `Arc` over the validator and
/// a `Clone`-able `CellStore`. Share it freely across async tasks.
///
/// # Examples
///
/// ```no_run
/// use aether::application::orchestrator::Orchestrator;
/// use aether::domain::cell::Priority;
/// use aether::infrastructure::storage::CellStore;
///
/// # #[tokio::main]
/// # async fn main() -> anyhow::Result<()> {
/// let store = CellStore::new(".").await?;
/// let orch  = Orchestrator::new(store);
///
/// let cell = orch.create_cell(
///     "Write ADR for embedding strategy".to_string(),
///     "Document the choice between ORT and a sidecar embedding service".to_string(),
///     vec!["docs".to_string(), "adr".to_string()],
///     Priority::Normal,
/// ).await?;
///
/// println!("created: {} ({})", cell.id(), &cell.content_hash()[..8]);
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct Orchestrator {
    store:     CellStore,
    validator: Arc<StateMachineValidator>,
}

impl Orchestrator {
    /// Constructs a new `Orchestrator` backed by `store`.
    pub fn new(store: CellStore) -> Self {
        Self {
            store,
            validator: Arc::new(StateMachineValidator::new()),
        }
    }

    // ── Write use-cases ───────────────────────────────────────────────────────

    /// Creates and persists a new [`Cell`] in the `Pending` state.
    ///
    /// # Errors
    ///
    /// Propagates storage I/O errors.
    #[tracing::instrument(
        name = "orchestrator.create_cell",
        skip(self),
        fields(title = %title)
    )]
    pub async fn create_cell(
        &self,
        title:       String,
        description: String,
        tags:        Vec<String>,
        priority:    Priority,
    ) -> Result<Cell> {
        let cell = Cell::new(title, description, tags, priority);
        self.store.put(&cell).await?;
        tracing::info!(cell.id = %cell.id(), cell.hash = %cell.content_hash(), "cell created");
        Ok(cell)
    }

    /// Transitions a cell (identified by content hash) to a new state.
    ///
    /// Performs a read-modify-write cycle: loads the current persisted cell,
    /// validates the transition, applies it, and writes back.
    ///
    /// # Errors
    ///
    /// - [`DomainError`] variants for invalid or unauthorised transitions.
    /// - Storage I/O errors.
    #[tracing::instrument(
        name = "orchestrator.transition_cell",
        skip(self),
        fields(cell.hash = %cell_hash, target = %target)
    )]
    pub async fn transition_cell(
        &self,
        cell_hash:    &str,
        target:       CellState,
        authority_id: Option<String>,
    ) -> Result<Cell> {
        let mut cell = self.store.get(cell_hash).await?;
        let transition = Transition { target, authority_id };

        cell.apply_transition(transition, &self.validator)
            .map_err(|e| anyhow!("{e}"))?;

        self.store.put(&cell).await?;
        tracing::info!(
            cell.id   = %cell.id(),
            new_state = %cell.state(),
            "cell transitioned"
        );
        Ok(cell)
    }

    /// Assigns an agent to a cell and atomically transitions it to `InProgress`.
    ///
    /// This is a convenience wrapper over `transition_cell` + `assign_to` that
    /// keeps the two mutations in a single read-modify-write cycle.
    ///
    /// # Errors
    ///
    /// Returns an error if the cell is not in `Pending` state (or any state
    /// from which `InProgress` is not reachable without a privileged transition).
    #[tracing::instrument(
        name = "orchestrator.assign_cell",
        skip(self),
        fields(cell.hash = %cell_hash, agent = %agent_id)
    )]
    pub async fn assign_cell(&self, cell_hash: &str, agent_id: String) -> Result<Cell> {
        let mut cell = self.store.get(cell_hash).await?;

        let transition = Transition {
            target:       CellState::InProgress,
            authority_id: None,
        };
        cell.apply_transition(transition, &self.validator)
            .map_err(|e| anyhow!("{e}"))?;

        cell.assign_to(agent_id.clone());
        self.store.put(&cell).await?;

        tracing::info!(cell.id = %cell.id(), agent = %agent_id, "cell assigned");
        Ok(cell)
    }

    // ── Read use-cases ────────────────────────────────────────────────────────

    /// Retrieves a [`Cell`] by its content hash.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::CellNotFound`] if the hash is not in the store.
    #[tracing::instrument(name = "orchestrator.get_cell", skip(self))]
    pub async fn get_cell(&self, hash: &str) -> Result<Cell, DomainError> {
        self.store.get(hash).await
    }

    /// Returns all cells persisted in the store, skipping corrupt records.
    #[tracing::instrument(name = "orchestrator.list_cells", skip(self))]
    pub async fn list_cells(&self) -> Result<Vec<Cell>> {
        self.store.load_all().await
    }

    /// Returns all cells whose current state matches `filter`.
    pub async fn list_cells_by_state(&self, filter: CellState) -> Result<Vec<Cell>> {
        Ok(self
            .list_cells()
            .await?
            .into_iter()
            .filter(|c| c.state() == filter)
            .collect())
    }
}
