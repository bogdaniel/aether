# Aether

> High-performance state orchestration engine for AI agent swarms.

[![CI](https://github.com/bogdaniel/aether/actions/workflows/ci.yml/badge.svg)](https://github.com/bogdaniel/aether/actions/workflows/ci.yml)
[![Crates.io](https://img.shields.io/crates/v/aether.svg)](https://crates.io/crates/aether)
[![docs.rs](https://docs.rs/aether/badge.svg)](https://docs.rs/aether)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

---

## Overview

Aether is a systems-level task orchestration engine built for AI agent swarms
that operate at scale. It models each unit of work as a **Cell** — a
content-addressed, formally typed entity with a lifecycle enforced by a
validated state machine. Key guarantees:

- **Invalid state transitions are structurally impossible** at the domain
  boundary, not just guarded by runtime checks.
- **Every Cell is content-addressable** via SHA-256, enabling natural
  deduplication and O(1) lookup without a separate index.
- **Semantic search operates offline** using a locally-loaded ONNX model — no
  external embedding API keys required.
- **Every state change emits a structured trace span** exportable to Jaeger,
  Honeycomb, or any OpenTelemetry Collector.

---

## Architecture

```
┌────────────────────────────────────────────────────────────┐
│  CLI (src/main.rs)                                         │
│  clap v4 · anyhow · tokio multi-thread runtime            │
└──────────────────────────┬─────────────────────────────────┘
                           │
┌──────────────────────────▼─────────────────────────────────┐
│  Application Layer (src/application/)                      │
│  Orchestrator — use-case coordinator                       │
│  Read-modify-write discipline for all mutations            │
└──────────────┬────────────────────────────┬────────────────┘
               │                            │
┌──────────────▼───────────┐  ┌────────────▼───────────────┐
│  Domain Layer            │  │  Infrastructure Layer       │
│  (src/domain/)           │  │  (src/infrastructure/)      │
│                          │  │                             │
│  Cell                    │  │  CellStore  — JSONL on disk │
│  CellState               │  │  Telemetry  — OTel / OTLP  │
│  StateMachineValidator   │  │  Embedding  — ONNX Runtime  │
│  DomainError             │  │                             │
└──────────────────────────┘  └─────────────────────────────┘
```

The codebase follows **Domain-Driven Design (DDD)** layering. The domain layer
has zero I/O dependencies and is trivially unit-testable in isolation.

---

## Cell State Machine

```text
              ┌─────────┐
        ┌────▶│ Pending │◀────────────────────┐
        │     └────┬────┘                     │
        │          │ [assign]           [reopen]†
        │          ▼                          │
[cancel]│   ┌────────────┐  [block]  ┌───────┴──┐
   †    │   │ InProgress │──────────▶│  Blocked  │
        │   └─────┬──────┘           └────┬──────┘
        │         │ [complete]       [unblock]
        │         ▼                       │
        │   ┌───────────┐◀───────────────-┘
        └───│ Completed │
            └─────┬─────┘
                  │ [close]†
                  ▼
             ┌────────┐
             │ Closed │
             └────┬───┘
                  │ [archive]†
                  ▼
             ┌──────────┐
             │ Archived │  ← terminal (verified by stateright model check)
             └──────────┘

† = privileged: requires a non-None authority_id
```

---

## Quick Start

### Prerequisites

- Rust ≥ 1.75 (`rustup update stable`)
- For OTLP export: a running OTEL Collector or Jaeger instance.
- For embedding: an ONNX sentence-transformer model (see [Setup](#embedding-setup)).

### Build

```sh
# Core + OTLP (default)
cargo build --release

# With local embedding support
cargo build --release --features embedding

# Everything
cargo build --release --features full
```

### Create a Cell

```sh
aether create \
  --title "Implement HNSW vector index" \
  --description "Sub-10ms P99 at 1M cells using LanceDB" \
  --tags ml,infra,search \
  --priority high
```

### List Cells

```sh
aether list
aether list --state pending
```

### Transition a Cell

```sh
# Assign to an agent (Pending → InProgress)
aether assign --hash <content-hash> --agent "agent:worker-001"

# Complete it (InProgress → Completed)
aether transition --hash <content-hash> --state completed

# Close (privileged — requires --authority)
aether transition --hash <content-hash> --state closed \
  --authority "agent:supervisor-001"
```

---

## Configuration

| Environment Variable | Default | Description |
|---|---|---|
| `AETHER_DATA_DIR` | `.` | Root directory for `.aether/` data store |
| `AETHER_OTLP_ENDPOINT` | _(none)_ | OTLP gRPC endpoint (e.g., `http://localhost:4317`) |
| `AETHER_LOG` | `aether=info` | `EnvFilter` log directive |
| `RUST_LOG` | _(none)_ | Overrides `AETHER_LOG` if set |

---

## Development

### Run Tests

```sh
cargo test                     # all tests
cargo test --test state_machine_tests   # lifecycle integration tests
cargo test --test storage_tests         # storage round-trip tests
cargo test --test model_check_tests     # stateright formal verification
```

### Run Benchmarks

```sh
cargo bench                    # all benchmark groups
cargo bench -- jsonl           # JSONL serialisation benchmarks
```

Criterion generates HTML reports at `target/criterion/`.

### Generate Documentation

```sh
cargo doc --open --no-deps --features otlp
```

---

## Embedding Setup

1. Download an ONNX sentence-transformer model:

   ```sh
   mkdir -p models
   # Example: all-MiniLM-L6-v2 from Hugging Face
   # Convert with optimum-cli: optimum-cli export onnx --model sentence-transformers/all-MiniLM-L6-v2 models/
   ```

2. Build with the `embedding` feature:

   ```sh
   cargo build --features embedding
   ```

3. The `EmbeddingEngine` is then available in `aether::infrastructure::embedding`.

> **Note:** The tokeniser pipeline in `embedding.rs` is a stub. Wire in the
> `tokenizers` crate (HuggingFace Rust) to complete the text → tensor pathway.

---

## Architecture Decision Records

All significant architectural decisions are documented in `docs/adr/`:

| ADR | Title | Status |
|---|---|---|
| [0001](docs/adr/0001-record-architecture-decisions.md) | Record Architecture Decisions | Accepted |

---

## License

Licensed under either of:

- **MIT License** ([LICENSE-MIT](LICENSE-MIT))
- **Apache License, Version 2.0** ([LICENSE-APACHE](LICENSE-APACHE))

at your option.

---

## Contributing

1. Fork the repository and create a feature branch.
2. Write tests for all new behaviour (TDD preferred).
3. For significant decisions, open a new ADR in `docs/adr/` as part of the PR.
4. Ensure `cargo fmt`, `cargo clippy`, and `cargo test` all pass.
5. Open a pull request against `main`.
