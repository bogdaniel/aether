//! Integration tests: CellStore JSONL persistence.
//!
//! Tests are run with a real (temp-dir backed) filesystem store, verifying
//! the full serialise → persist → deserialise round-trip without mocking.

use aether::domain::cell::{Cell, Priority};
use aether::domain::errors::DomainError;
use aether::infrastructure::storage::CellStore;
use tempfile::TempDir;

// ── Helpers ───────────────────────────────────────────────────────────────────

async fn make_store() -> (CellStore, TempDir) {
    let dir = TempDir::new().expect("failed to create temp dir");
    let store = CellStore::new(dir.path()).await.expect("failed to create store");
    (store, dir)
}

fn cell(title: &str) -> Cell {
    Cell::new(
        title.to_string(),
        format!("Description for {title}"),
        vec!["test".to_string()],
        Priority::Normal,
    )
}

// ── Round-trip ────────────────────────────────────────────────────────────────

#[tokio::test]
async fn put_and_get_round_trip() {
    let (store, _dir) = make_store().await;
    let c = cell("Round-trip test");

    store.put(&c).await.unwrap();

    let retrieved = store.get(c.content_hash()).await.unwrap();
    assert_eq!(retrieved.id(),           c.id());
    assert_eq!(retrieved.title(),        c.title());
    assert_eq!(retrieved.state(),        c.state());
    assert_eq!(retrieved.content_hash(), c.content_hash());
    assert_eq!(retrieved.priority(),     c.priority());
}

// ── Existence checks ──────────────────────────────────────────────────────────

#[tokio::test]
async fn exists_false_before_put() {
    let (store, _dir) = make_store().await;
    assert!(!store.exists("deadbeef").await);
}

#[tokio::test]
async fn exists_true_after_put() {
    let (store, _dir) = make_store().await;
    let c = cell("Existence check");
    store.put(&c).await.unwrap();
    assert!(store.exists(c.content_hash()).await);
}

// ── Error cases ───────────────────────────────────────────────────────────────

#[tokio::test]
async fn get_missing_returns_cell_not_found() {
    let (store, _dir) = make_store().await;
    let err = store.get("000000000000000000000000000000000000000000000000000000000000dead").await.unwrap_err();
    assert!(matches!(err, DomainError::CellNotFound(_)));
}

// ── Bulk operations ───────────────────────────────────────────────────────────

#[tokio::test]
async fn load_all_returns_every_persisted_cell() {
    let (store, _dir) = make_store().await;

    for i in 0..7 {
        store.put(&cell(&format!("Cell {i}"))).await.unwrap();
    }

    let all = store.load_all().await.unwrap();
    assert_eq!(all.len(), 7);
}

#[tokio::test]
async fn list_hashes_matches_put_count() {
    let (store, _dir) = make_store().await;

    for i in 0..4 {
        store.put(&cell(&format!("Hash list {i}"))).await.unwrap();
    }

    assert_eq!(store.list_hashes().await.unwrap().len(), 4);
}

// ── Idempotency ───────────────────────────────────────────────────────────────

#[tokio::test]
async fn idempotent_put_does_not_create_duplicates() {
    let (store, _dir) = make_store().await;
    let c = cell("Idempotent write");

    store.put(&c).await.unwrap();
    store.put(&c).await.unwrap();
    store.put(&c).await.unwrap();

    assert_eq!(store.load_all().await.unwrap().len(), 1);
}

// ── Content integrity ─────────────────────────────────────────────────────────

#[tokio::test]
async fn retrieved_cell_passes_integrity_check() {
    let (store, _dir) = make_store().await;
    let c = cell("Integrity verified cell");

    store.put(&c).await.unwrap();

    let retrieved = store.get(c.content_hash()).await.unwrap();
    assert!(
        retrieved.verify_integrity().is_ok(),
        "retrieved cell failed integrity check — possible store corruption"
    );
}

// ── Multiple distinct cells ───────────────────────────────────────────────────

#[tokio::test]
async fn distinct_cells_stored_independently() {
    let (store, _dir) = make_store().await;

    let c1 = cell("Alpha task");
    let c2 = cell("Beta task");
    assert_ne!(c1.content_hash(), c2.content_hash(), "test cells must differ");

    store.put(&c1).await.unwrap();
    store.put(&c2).await.unwrap();

    let r1 = store.get(c1.content_hash()).await.unwrap();
    let r2 = store.get(c2.content_hash()).await.unwrap();

    assert_eq!(r1.id(), c1.id());
    assert_eq!(r2.id(), c2.id());
    assert_ne!(r1.id(), r2.id());
}
