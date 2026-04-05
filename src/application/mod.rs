//! The application layer: use-case coordinators and workflow orchestration.
//!
//! This layer consumes domain types and delegates to infrastructure adapters.
//! It owns transaction boundaries and composes domain operations into
//! higher-level, externally-visible flows.
//!
//! ## Modules
//!
//! | Module | Contents |
//! |---|---|
//! | [`orchestrator`] | `Orchestrator` — the primary application service |

pub mod orchestrator;
