//! The infrastructure layer: persistence, telemetry, and external integrations.
//!
//! Adapters in this layer implement domain interfaces using concrete technologies
//! (async filesystem I/O, ONNX Runtime, OpenTelemetry), keeping the domain and
//! application layers technology-agnostic.
//!
//! ## Modules
//!
//! | Module | Feature | Contents |
//! |---|---|---|
//! | [`storage`] | always | Content-addressable JSONL persistence for `Cell`s |
//! | [`telemetry`] | always | `tracing` + optional OTLP export initialisation |
//! | [`embedding`] | `"embedding"` | Local ONNX-based dense vector embedding engine |

pub mod embedding;
pub mod storage;
pub mod telemetry;
