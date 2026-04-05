//! Criterion benchmarks for the core Aether hot paths.
//!
//! Run with:
//! ```sh
//! cargo bench                        # all benchmarks
//! cargo bench -- cell_creation       # specific benchmark
//! cargo bench -- --output-format bencher  # CI-friendly output
//! ```
//!
//! HTML reports are generated under `target/criterion/`.

use criterion::{
    black_box, criterion_group, criterion_main, BenchmarkId, Criterion, Throughput,
};

use aether::domain::cell::{Cell, Priority};
use aether::domain::state_machine::{CellState, StateMachineValidator, Transition};

// ── Cell creation & hashing ───────────────────────────────────────────────────

fn bench_cell_creation(c: &mut Criterion) {
    c.bench_function("cell_creation/single", |b| {
        b.iter(|| {
            Cell::new(
                black_box("Implement semantic search index".to_string()),
                black_box("Build HNSW index over MiniLM embeddings for sub-10ms P99".to_string()),
                black_box(vec!["ml".to_string(), "infra".to_string(), "search".to_string()]),
                black_box(Priority::High),
            )
        })
    });
}

fn bench_content_hash_throughput(c: &mut Criterion) {
    let mut group = c.benchmark_group("content_hash/throughput");

    for count in [100u64, 1_000, 10_000] {
        group.throughput(Throughput::Elements(count));
        group.bench_with_input(
            BenchmarkId::from_parameter(count),
            &count,
            |b, &n| {
                b.iter(|| {
                    for i in 0..n {
                        black_box(Cell::new(
                            format!("Cell {i}"),
                            format!("Description for cell number {i}"),
                            vec![format!("tag-{}", i % 10), "bench".to_string()],
                            Priority::Normal,
                        ));
                    }
                })
            },
        );
    }

    group.finish();
}

// ── State machine validation ──────────────────────────────────────────────────

fn bench_state_validation(c: &mut Criterion) {
    let validator = StateMachineValidator::new();
    let cell_id   = uuid::Uuid::new_v4();

    let mut group = c.benchmark_group("state_machine/validation");

    group.bench_function("valid_transition", |b| {
        let t = Transition { target: CellState::InProgress, authority_id: None };
        b.iter(|| validator.validate(black_box(cell_id), black_box(CellState::Pending), black_box(&t)));
    });

    group.bench_function("invalid_transition", |b| {
        let t = Transition { target: CellState::Archived, authority_id: None };
        b.iter(|| validator.validate(black_box(cell_id), black_box(CellState::Pending), black_box(&t)));
    });

    group.bench_function("privileged_no_auth", |b| {
        let t = Transition { target: CellState::Closed, authority_id: None };
        b.iter(|| validator.validate(black_box(cell_id), black_box(CellState::Completed), black_box(&t)));
    });

    group.finish();
}

fn bench_validation_10k_throughput(c: &mut Criterion) {
    let validator = StateMachineValidator::new();
    let cell_id   = uuid::Uuid::new_v4();

    let mut group = c.benchmark_group("state_machine/throughput");
    group.throughput(Throughput::Elements(10_000));

    group.bench_function("10k_valid_validations", |b| {
        let t = Transition { target: CellState::InProgress, authority_id: None };
        b.iter(|| {
            for _ in 0..10_000 {
                let _ = validator.validate(
                    black_box(cell_id),
                    black_box(CellState::Pending),
                    black_box(&t),
                );
            }
        });
    });

    group.finish();
}

// ── JSONL serialisation ───────────────────────────────────────────────────────

fn bench_jsonl_serialisation(c: &mut Criterion) {
    let cells: Vec<Cell> = (0..10_000)
        .map(|i| {
            Cell::new(
                format!("Cell {i}"),
                format!("A detailed description for benchmark cell number {i}"),
                vec![format!("tag-{}", i % 20), "benchmark".to_string()],
                Priority::Normal,
            )
        })
        .collect();

    let serialised: Vec<String> = cells
        .iter()
        .map(|c| serde_json::to_string(c).unwrap())
        .collect();

    let mut group = c.benchmark_group("jsonl/10k_cells");
    group.throughput(Throughput::Elements(10_000));

    group.bench_function("serialise", |b| {
        b.iter(|| {
            let mut buf = String::with_capacity(512 * 10_000);
            for cell in &cells {
                buf.push_str(&serde_json::to_string(black_box(cell)).unwrap());
                buf.push('\n');
            }
            black_box(buf)
        });
    });

    group.bench_function("deserialise", |b| {
        b.iter(|| {
            let result: Vec<Cell> = serialised
                .iter()
                .map(|s| serde_json::from_str(black_box(s.as_str())).unwrap())
                .collect();
            black_box(result)
        });
    });

    group.finish();
}

// ── Graph resolution (successor enumeration) ──────────────────────────────────

fn bench_successor_enumeration(c: &mut Criterion) {
    let validator = StateMachineValidator::new();

    c.bench_function("graph/successor_enumeration_all_states", |b| {
        let states = [
            CellState::Pending,
            CellState::InProgress,
            CellState::Blocked,
            CellState::Completed,
            CellState::Closed,
            CellState::Archived,
        ];
        b.iter(|| {
            for &state in &states {
                black_box(validator.successors(black_box(state)));
            }
        });
    });
}

// ── Criterion groups ──────────────────────────────────────────────────────────

criterion_group!(
    cell_ops,
    bench_cell_creation,
    bench_content_hash_throughput,
);

criterion_group!(
    state_machine_ops,
    bench_state_validation,
    bench_validation_10k_throughput,
    bench_successor_enumeration,
);

criterion_group!(
    serialisation,
    bench_jsonl_serialisation,
);

criterion_main!(cell_ops, state_machine_ops, serialisation);
