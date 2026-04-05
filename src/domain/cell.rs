//! The `Cell` domain entity: a content-addressable, atomic unit of work.
//!
//! A `Cell` is the fundamental building block of the Aether swarm. Every cell
//! is identified both by a random [`Uuid`] (for runtime reference) *and* by a
//! deterministic SHA-256 content hash derived from its immutable fields
//! (`title`, `description`, `tags`). This dual identity enables:
//!
//! - **O(1) deduplication** — two cells with identical content share a hash.
//! - **Tamper detection** — any modification to content fields changes the hash.
//! - **Content-addressed storage** — files are named `<hash>.jsonl`, making
//!   the filesystem itself a content-addressable index.
//!
//! Mutable fields (`state`, `assigned_agent`, `updated_at`) are tracked
//! separately and do **not** affect the content hash.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::domain::errors::DomainError;
use crate::domain::state_machine::{CellState, StateMachineValidator, Transition};

/// Scheduling priority for a `Cell`.
///
/// Agents and schedulers may use this hint to order work queues. The variants
/// are ordered: `Low < Normal < High < Critical`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    Low      = 0,
    Normal   = 1,
    High     = 2,
    Critical = 3,
}

impl std::fmt::Display for Priority {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Priority::Low      => f.write_str("low"),
            Priority::Normal   => f.write_str("normal"),
            Priority::High     => f.write_str("high"),
            Priority::Critical => f.write_str("critical"),
        }
    }
}

/// A `Cell` — a discrete, atomic unit of work in the Aether agent swarm.
///
/// # Content Addressing
///
/// The `content_hash` field is a hex-encoded SHA-256 digest computed over the
/// cell's immutable content fields with null-byte separators:
///
/// ```text
/// SHA-256( title \x00 description \x00 tag[0] \x00 tag[1] \x00 … )
/// ```
///
/// # Examples
///
/// ```
/// use aether::domain::cell::{Cell, Priority};
/// use aether::domain::state_machine::CellState;
///
/// let cell = Cell::new(
///     "Implement HNSW index".to_string(),
///     "Build approximate-nearest-neighbour index over cell embeddings".to_string(),
///     vec!["infra".to_string(), "search".to_string()],
///     Priority::High,
/// );
///
/// assert_eq!(cell.state(), CellState::Pending);
/// assert_eq!(cell.content_hash().len(), 64); // 32 bytes → 64 hex chars
/// ```
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Cell {
    id:             Uuid,
    title:          String,
    description:    String,
    tags:           Vec<String>,
    priority:       Priority,
    state:          CellState,
    content_hash:   String,
    created_at:     DateTime<Utc>,
    updated_at:     DateTime<Utc>,
    assigned_agent: Option<String>,
    parent_id:      Option<Uuid>,
}

impl Cell {
    /// Creates a new `Cell` in the [`CellState::Pending`] state.
    ///
    /// The `content_hash` is derived deterministically from `title`,
    /// `description`, and `tags` — independent of `priority`, `id`, or time.
    ///
    /// # Examples
    ///
    /// ```
    /// use aether::domain::cell::{Cell, Priority};
    ///
    /// let cell = Cell::new(
    ///     "Migrate auth middleware".to_string(),
    ///     "Replace legacy JWT lib with a FIPS-140-2 compliant alternative".to_string(),
    ///     vec!["security".to_string(), "auth".to_string()],
    ///     Priority::Critical,
    /// );
    /// assert!(!cell.content_hash().is_empty());
    /// ```
    pub fn new(
        title:       String,
        description: String,
        tags:        Vec<String>,
        priority:    Priority,
    ) -> Self {
        let content_hash = Self::compute_hash(&title, &description, &tags);
        let now = Utc::now();
        Self {
            id: Uuid::new_v4(),
            title,
            description,
            tags,
            priority,
            state: CellState::Pending,
            content_hash,
            created_at: now,
            updated_at: now,
            assigned_agent: None,
            parent_id: None,
        }
    }

    /// Reconstructs a `Cell` from a trusted (e.g., deserialized) source and
    /// verifies that the stored `content_hash` matches the recomputed value.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::HashMismatch`] if verification fails.
    pub fn verify_integrity(&self) -> Result<(), DomainError> {
        let expected = Self::compute_hash(&self.title, &self.description, &self.tags);
        if expected != self.content_hash {
            return Err(DomainError::HashMismatch {
                expected,
                actual: self.content_hash.clone(),
            });
        }
        Ok(())
    }

    /// Applies a validated state transition.
    ///
    /// The transition is checked by `validator` before being applied. If
    /// validation fails, the cell's state is left **unchanged**.
    ///
    /// # Errors
    ///
    /// Propagates any [`DomainError`] raised by [`StateMachineValidator::validate`].
    ///
    /// # Examples
    ///
    /// ```
    /// use aether::domain::cell::{Cell, Priority};
    /// use aether::domain::state_machine::{CellState, StateMachineValidator, Transition};
    ///
    /// let validator = StateMachineValidator::new();
    /// let mut cell = Cell::new("Task".to_string(), "".to_string(), vec![], Priority::Normal);
    ///
    /// let t = Transition { target: CellState::InProgress, authority_id: None };
    /// let new_state = cell.apply_transition(t, &validator).unwrap();
    /// assert_eq!(new_state, CellState::InProgress);
    /// ```
    pub fn apply_transition(
        &mut self,
        transition: Transition,
        validator: &StateMachineValidator,
    ) -> Result<CellState, DomainError> {
        validator.validate(self.id, self.state, &transition)?;

        let previous = self.state;
        self.state = transition.target;
        self.updated_at = Utc::now();

        tracing::debug!(
            cell.id       = %self.id,
            cell.title    = %self.title,
            previous_state = %previous,
            new_state      = %self.state,
            "cell state transition applied"
        );

        Ok(self.state)
    }

    /// Assigns this cell to an agent.
    ///
    /// This is a mutable metadata operation that does **not** trigger a state
    /// transition. Callers should call [`apply_transition`] to `InProgress`
    /// as a separate, validated step.
    pub fn assign_to(&mut self, agent_id: String) {
        self.assigned_agent = Some(agent_id);
        self.updated_at = Utc::now();
    }

    /// Links this cell to a parent cell, establishing a dependency hierarchy.
    pub fn set_parent(&mut self, parent_id: Uuid) {
        self.parent_id = Some(parent_id);
        self.updated_at = Utc::now();
    }

    // ── Content-addressing ────────────────────────────────────────────────────

    /// Computes the SHA-256 content hash from immutable cell fields.
    ///
    /// Fields are concatenated with `\x00` null-byte separators to prevent
    /// hash collisions from adjacent field concatenation.
    fn compute_hash(title: &str, description: &str, tags: &[String]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(title.as_bytes());
        hasher.update(b"\x00");
        hasher.update(description.as_bytes());
        hasher.update(b"\x00");
        for tag in tags {
            hasher.update(tag.as_bytes());
            hasher.update(b"\x00");
        }
        hex::encode(hasher.finalize())
    }

    // ── Accessors ─────────────────────────────────────────────────────────────

    pub fn id(&self)             -> Uuid              { self.id }
    pub fn title(&self)          -> &str              { &self.title }
    pub fn description(&self)    -> &str              { &self.description }
    pub fn tags(&self)           -> &[String]         { &self.tags }
    pub fn priority(&self)       -> Priority          { self.priority }
    pub fn state(&self)          -> CellState         { self.state }
    pub fn content_hash(&self)   -> &str              { &self.content_hash }
    pub fn created_at(&self)     -> DateTime<Utc>     { self.created_at }
    pub fn updated_at(&self)     -> DateTime<Utc>     { self.updated_at }
    pub fn assigned_agent(&self) -> Option<&str>      { self.assigned_agent.as_deref() }
    pub fn parent_id(&self)      -> Option<Uuid>      { self.parent_id }
}

// ── Unit Tests ──────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn cell() -> Cell {
        Cell::new(
            "Test cell".to_string(),
            "A test description".to_string(),
            vec!["test".to_string(), "unit".to_string()],
            Priority::Normal,
        )
    }

    #[test]
    fn new_cell_starts_in_pending() {
        assert_eq!(cell().state(), CellState::Pending);
    }

    #[test]
    fn content_hash_is_64_hex_chars() {
        assert_eq!(cell().content_hash().len(), 64);
    }

    #[test]
    fn content_hash_is_deterministic() {
        let c1 = Cell::new("A".into(), "B".into(), vec![], Priority::Low);
        let c2 = Cell::new("A".into(), "B".into(), vec![], Priority::Low);
        assert_eq!(c1.content_hash(), c2.content_hash());
    }

    #[test]
    fn different_content_produces_different_hash() {
        let c1 = Cell::new("A".into(), "B".into(), vec![], Priority::Low);
        let c2 = Cell::new("C".into(), "D".into(), vec![], Priority::Low);
        assert_ne!(c1.content_hash(), c2.content_hash());
    }

    #[test]
    fn priority_does_not_affect_hash() {
        let c1 = Cell::new("A".into(), "B".into(), vec![], Priority::Low);
        let c2 = Cell::new("A".into(), "B".into(), vec![], Priority::Critical);
        assert_eq!(c1.content_hash(), c2.content_hash());
    }

    #[test]
    fn tag_order_affects_hash() {
        // Tags are concatenated in order — swapping should yield different hashes.
        let c1 = Cell::new("T".into(), "D".into(), vec!["a".into(), "b".into()], Priority::Normal);
        let c2 = Cell::new("T".into(), "D".into(), vec!["b".into(), "a".into()], Priority::Normal);
        assert_ne!(c1.content_hash(), c2.content_hash());
    }

    #[test]
    fn valid_transition_updates_state() {
        let validator = StateMachineValidator::new();
        let mut c = cell();
        let t = Transition { target: CellState::InProgress, authority_id: None };
        assert_eq!(c.apply_transition(t, &validator).unwrap(), CellState::InProgress);
        assert_eq!(c.state(), CellState::InProgress);
    }

    #[test]
    fn invalid_transition_leaves_state_unchanged() {
        let validator = StateMachineValidator::new();
        let mut c = cell();
        let t = Transition { target: CellState::Archived, authority_id: None };
        assert!(c.apply_transition(t, &validator).is_err());
        assert_eq!(c.state(), CellState::Pending);
    }

    #[test]
    fn verify_integrity_passes_for_fresh_cell() {
        assert!(cell().verify_integrity().is_ok());
    }

    #[test]
    fn assign_to_sets_agent() {
        let mut c = cell();
        c.assign_to("agent:alpha-001".to_string());
        assert_eq!(c.assigned_agent(), Some("agent:alpha-001"));
    }

    #[test]
    fn set_parent_links_cell() {
        let mut c = cell();
        let parent = Uuid::new_v4();
        c.set_parent(parent);
        assert_eq!(c.parent_id(), Some(parent));
    }
}
