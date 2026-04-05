//! # Aether
//!
//! **Aether** is a high-performance, enterprise-grade state orchestration engine
//! for AI agent swarms. It provides:
//!
//! - **Formal state verification** — a validated state machine makes invalid
//!   `Cell` transitions structurally impossible at the domain boundary.
//! - **Content-addressable storage** — tasks (`Cell`s) are persisted as JSONL
//!   and indexed by their SHA-256 content hash, enabling O(1) lookup and
//!   natural deduplication.
//! - **Semantic search** — optional local ONNX-based embeddings (feature
//!   `"embedding"`) provide vector similarity search with zero external API
//!   dependencies.
//! - **Full observability** — structured JSON logs and optional OTLP/gRPC trace
//!   export (feature `"otlp"`, on by default) to Jaeger, Honeycomb, or any
//!   OpenTelemetry Collector.
//!
//! ## Architecture
//!
//! The crate is organised in three DDD layers:
//!
//! | Layer | Module | Responsibility |
//! |---|---|---|
//! | Domain | [`domain`] | Core entities (`Cell`), state machine invariants |
//! | Application | [`application`] | Use-case orchestration (`Orchestrator`) |
//! | Infrastructure | [`infrastructure`] | Storage, telemetry, embedding runtime |
//!
//! ## Quick Start
//!
//! ```no_run
//! use aether::application::orchestrator::Orchestrator;
//! use aether::domain::cell::Priority;
//! use aether::domain::state_machine::CellState;
//! use aether::infrastructure::storage::CellStore;
//!
//! # #[tokio::main]
//! # async fn main() -> anyhow::Result<()> {
//! let store = CellStore::new(".").await?;
//! let orch  = Orchestrator::new(store);
//!
//! // Create a new work item
//! let cell = orch.create_cell(
//!     "Design embedding pipeline".to_string(),
//!     "Benchmark HNSW vs. IVF for 1M cells at sub-10ms P99".to_string(),
//!     vec!["ml".to_string(), "infra".to_string()],
//!     Priority::High,
//! ).await?;
//!
//! println!("Created: {} (hash: {})", cell.id(), &cell.content_hash()[..8]);
//!
//! // Assign it to an agent (Pending → InProgress)
//! orch.assign_cell(cell.content_hash(), "agent:worker-001".to_string()).await?;
//! # Ok(())
//! # }
//! ```

pub mod application;
pub mod domain;
pub mod infrastructure;
