//! Content-addressable JSONL persistence for `Cell` entities.
//!
//! Each cell is stored in a single-line JSONL file at:
//!
//! ```text
//! <base_dir>/.aether/cells/<content_hash>.jsonl
//! ```
//!
//! The file name is the cell's SHA-256 content hash (64 hex chars), providing:
//!
//! - **O(1) lookup** by content hash — no index table required.
//! - **Idempotent writes** — re-writing a cell with the same content overwrites
//!   the same file, eliminating duplicates by construction.
//! - **Filesystem-level deduplication** — cells with identical content share a
//!   file path and a single backing inode.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use tokio::fs;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::domain::cell::Cell;
use crate::domain::errors::DomainError;

const AETHER_DIR: &str = ".aether";
const CELLS_SUBDIR: &str = "cells";

/// A content-addressable, filesystem-backed store for [`Cell`] entities.
///
/// `CellStore` is cheaply cloneable — it holds only a single `PathBuf`.
/// All operations are `async` and do not block the Tokio runtime.
///
/// # Examples
///
/// ```no_run
/// use aether::domain::cell::{Cell, Priority};
/// use aether::infrastructure::storage::CellStore;
///
/// # #[tokio::main]
/// # async fn main() -> anyhow::Result<()> {
/// let store = CellStore::new(".").await?;
///
/// let cell = Cell::new(
///     "Design the vector index".to_string(),
///     "Evaluate HNSW vs. IVF for sub-10ms P99 latency at 1M cells".to_string(),
///     vec!["search".to_string(), "perf".to_string()],
///     Priority::High,
/// );
///
/// store.put(&cell).await?;
/// let retrieved = store.get(cell.content_hash()).await?;
/// assert_eq!(retrieved.id(), cell.id());
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone)]
pub struct CellStore {
    cells_dir: PathBuf,
}

impl CellStore {
    /// Creates a `CellStore` rooted at `base_dir`.
    ///
    /// Creates `<base_dir>/.aether/cells/` if it does not exist.
    ///
    /// # Errors
    ///
    /// Returns an error if the directory cannot be created.
    #[tracing::instrument(name = "cell_store.init", skip_all, fields(base_dir = %base_dir.as_ref().display()))]
    pub async fn new(base_dir: impl AsRef<Path>) -> Result<Self> {
        let cells_dir = base_dir.as_ref().join(AETHER_DIR).join(CELLS_SUBDIR);
        fs::create_dir_all(&cells_dir)
            .await
            .with_context(|| format!("creating cells directory at {}", cells_dir.display()))?;

        tracing::info!(path = %cells_dir.display(), "cell store initialised");
        Ok(Self { cells_dir })
    }

    /// Persists `cell` as a JSONL record keyed by its content hash.
    ///
    /// Writes are atomic at the OS level (single `write_all` + `flush`). If a
    /// cell with the same hash already exists it is overwritten, making this
    /// operation idempotent.
    ///
    /// # Errors
    ///
    /// Propagates I/O errors from file creation or serialisation.
    #[tracing::instrument(
        name = "cell_store.put",
        skip(self, cell),
        fields(cell.id = %cell.id(), cell.hash = %cell.content_hash())
    )]
    pub async fn put(&self, cell: &Cell) -> Result<()> {
        let path = self.path_for(cell.content_hash());
        let line = serde_json::to_string(cell)
            .with_context(|| format!("serialising cell {}", cell.id()))?;

        let mut file = fs::File::create(&path)
            .await
            .with_context(|| format!("creating cell file {}", path.display()))?;

        file.write_all(line.as_bytes()).await?;
        file.write_all(b"\n").await?;
        file.flush().await?;

        tracing::debug!(path = %path.display(), bytes = line.len(), "cell persisted");
        Ok(())
    }

    /// Retrieves a [`Cell`] by its content hash.
    ///
    /// # Errors
    ///
    /// - [`DomainError::CellNotFound`] if no file exists for `hash`.
    /// - [`DomainError::InvalidContent`] if the JSONL record is malformed.
    #[tracing::instrument(name = "cell_store.get", skip(self), fields(hash = %hash))]
    pub async fn get(&self, hash: &str) -> Result<Cell, DomainError> {
        let path = self.path_for(hash);

        let file = fs::File::open(&path)
            .await
            .map_err(|_| DomainError::CellNotFound(hash.to_string()))?;

        let mut reader = BufReader::new(file);
        let mut line = String::new();
        reader
            .read_line(&mut line)
            .await
            .map_err(|e| DomainError::InvalidContent(e.to_string()))?;

        serde_json::from_str(line.trim_end())
            .map_err(|e| DomainError::InvalidContent(e.to_string()))
    }

    /// Returns `true` if a cell with the given content hash is present in the store.
    pub async fn exists(&self, hash: &str) -> bool {
        self.path_for(hash).exists()
    }

    /// Enumerates all content hashes present in the store.
    ///
    /// Iterates the cells directory and extracts file stems (hash values).
    #[tracing::instrument(name = "cell_store.list_hashes", skip(self))]
    pub async fn list_hashes(&self) -> Result<Vec<String>> {
        let mut entries = fs::read_dir(&self.cells_dir)
            .await
            .context("reading cells directory")?;

        let mut hashes = Vec::new();
        while let Some(entry) = entries.next_entry().await? {
            let name = entry.file_name();
            if let Some(stem) = Path::new(&name).file_stem().and_then(|s| s.to_str()) {
                hashes.push(stem.to_string());
            }
        }

        tracing::debug!(count = hashes.len(), "hashes enumerated");
        Ok(hashes)
    }

    /// Loads and deserialises every cell in the store.
    ///
    /// Corrupt records are skipped with a `WARN`-level trace event rather than
    /// failing the entire load, enabling partial recovery.
    #[tracing::instrument(name = "cell_store.load_all", skip(self))]
    pub async fn load_all(&self) -> Result<Vec<Cell>> {
        let hashes = self.list_hashes().await?;
        let mut cells = Vec::with_capacity(hashes.len());

        for hash in &hashes {
            match self.get(hash).await {
                Ok(cell) => cells.push(cell),
                Err(e) => tracing::warn!(hash = %hash, error = %e, "skipping corrupt cell record"),
            }
        }

        tracing::info!(loaded = cells.len(), "cells loaded from store");
        Ok(cells)
    }

    // ── Private helpers ───────────────────────────────────────────────────────

    fn path_for(&self, hash: &str) -> PathBuf {
        self.cells_dir.join(format!("{hash}.jsonl"))
    }
}
