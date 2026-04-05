# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Commands

```sh
# Build (core + OTLP, the default feature set)
cargo build

# Build with all features (includes ONNX + LanceDB — requires native libs)
cargo build --features full

# Run all tests (no native-lib features required)
cargo test --no-default-features

# Run tests with OTLP feature active
cargo test --features otlp

# Run a single test by name (substring match)
cargo test --no-default-features domain::state_machine::tests::archived_is_terminal
cargo test --no-default-features -- cancel_from_pending_requires_authority

# Run only one integration test file
cargo test --no-default-features --test state_machine_tests
cargo test --no-default-features --test storage_tests
cargo test --no-default-features --test model_check_tests

# Lint
cargo clippy --features otlp -- -D warnings

# Format check / apply
cargo fmt --check
cargo fmt

# Benchmarks (all groups)
cargo bench

# Run a specific benchmark group
cargo bench -- jsonl
cargo bench -- state_machine

# Docs (with intra-doc link validation)
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --features otlp --open
```

## Architecture

### Layer Boundaries (DDD)

The codebase enforces three layers with strict dependency rules:

```
CLI (main.rs)
  └─▶ application::orchestrator   (use-case coordinator)
        ├─▶ domain::*             (entities, state machine, errors — zero I/O)
        └─▶ infrastructure::*     (storage, telemetry, embedding)
```

The **domain layer** (`src/domain/`) has no async, no I/O, no framework deps. Every invariant is expressible as a pure Rust unit test. Never add `tokio`, file I/O, or trait objects here.

The **application layer** (`src/application/orchestrator.rs`) owns read-modify-write cycles: it always re-reads from the store before mutating, then writes back. This prevents stale in-memory state from propagating to disk.

### State Machine — the core invariant

`StateMachineValidator` (`src/domain/state_machine.rs`) is the single source of truth for valid `Cell` transitions. It holds two `HashSet<(CellState, CellState)>`:

- **`allowed`** — structural validity. Any pair not in this set is rejected with `DomainError::InvalidTransition`.
- **`privileged`** — authorization. These pairs are structurally allowed but additionally require a non-`None` `authority_id`, or they return `DomainError::UnauthorizedTransition`.

`StateMachineValidator` is stateless and `Send + Sync`; share it via `Arc`. The validator is called inside `Cell::apply_transition`, which leaves `self.state` **unchanged on any error**.

The transition table is formally verified by `tests/model_check_tests.rs` using `stateright`'s exhaustive BFS. If you add a state or transition, update `build_allowed_transitions()` and `PRIVILEGED_TRANSITIONS` in `state_machine.rs`, then re-run the model check.

### Content Addressing

`Cell::content_hash` is a 64-char hex SHA-256 derived from `title + description + tags` (null-byte separated). Mutable fields (`state`, `assigned_agent`, timestamps) do **not** affect the hash. This means:

- Two cells with identical content share the same `.jsonl` filename in `.aether/cells/`.
- Writing the same cell twice is idempotent (`CellStore::put` uses `File::create`, which truncates).
- `Cell::verify_integrity()` can detect post-serialisation tampering by recomputing the hash.

### Feature Flags

| Feature | Gate | What it adds |
|---|---|---|
| `otlp` | **default** | `tracing-opentelemetry` + OTLP/gRPC export via tonic |
| `embedding` | opt-in | `ort` ONNX Runtime session for local dense embeddings |
| `vector-store` | opt-in | `lancedb` + arrow types for vector similarity search |
| `full` | opt-in | all of the above |

`src/infrastructure/embedding.rs` is gated with `#![cfg(feature = "embedding")]` at the file level. `src/infrastructure/telemetry.rs` has `#[cfg(feature = "otlp")]` blocks for the OTLP branch, falling back to stdout JSON.

Run `cargo check --no-default-features` for the fastest compile cycle; `cargo check` for the full default surface including OTLP.

### Dependency Notes

- `ort` is pinned at `"2.0.0-rc.12"` because the 2.x stable release hasn't shipped. Update this when `ort = "2"` resolves without `--pre` on crates.io.
- `opentelemetry`, `opentelemetry_sdk`, `tracing-opentelemetry`, and `opentelemetry-otlp` must stay version-aligned (0.23 / 0.23 / 0.24 / 0.16). Bumping one usually requires bumping all four.
- The `stateright` dependency is **dev-only** (`[dev-dependencies]`); it is never compiled into the production binary.

### Adding a new Cell state or transition

1. Add the variant to `CellState` in `src/domain/state_machine.rs`.
2. Update `build_allowed_transitions()` with valid `(from, to)` pairs.
3. If the transition is privileged, add it to `PRIVILEGED_TRANSITIONS`.
4. Update the ASCII state diagram at the top of that file.
5. Update the CLI `parse_state()` match arm in `src/main.rs`.
6. Run `cargo test --no-default-features --test model_check_tests` to re-verify.
