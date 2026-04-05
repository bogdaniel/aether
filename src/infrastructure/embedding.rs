//! Local, dependency-free embedding generation via ONNX Runtime.
//!
//! This module provides [`EmbeddingEngine`], which runs an ONNX-format sentence
//! transformer model (e.g., `all-MiniLM-L6-v2`) entirely in-process using the
//! [ORT](https://ort.pyke.io/) crate. No external API keys or network calls are
//! required at inference time.
//!
//! # Setup
//!
//! 1. Download your preferred ONNX sentence-transformer model.
//! 2. Place it at a known path (e.g., `models/all-MiniLM-L6-v2.onnx`).
//! 3. Construct an [`EmbeddingEngine`] and call [`embed`](EmbeddingEngine::embed).
//!
//! # Architecture Note
//!
//! The full tokenisation pipeline (converting raw text → `input_ids`,
//! `attention_mask`, `token_type_ids`) is model-specific. This module provides
//! the ONNX session management boundary; wire in the `tokenizers` crate or a
//! custom BPE tokeniser to complete the pipeline.
//!
//! This module is compiled only when the `"embedding"` feature flag is enabled.
//! See `Cargo.toml` for details.

#![cfg(feature = "embedding")]

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use ort::{GraphOptimizationLevel, Session};

/// Embedding vector dimensionality for `all-MiniLM-L6-v2`.
///
/// Override this constant when using a model with a different output dimension.
pub const DEFAULT_EMBEDDING_DIM: usize = 384;

/// A local embedding engine backed by an ONNX model session.
///
/// The underlying [`Session`] is wrapped in an `Arc` so `EmbeddingEngine` can
/// be cheaply cloned and shared across async tasks without re-loading the model.
///
/// # Examples
///
/// ```no_run
/// use aether::infrastructure::embedding::EmbeddingEngine;
///
/// # #[tokio::main]
/// # async fn main() -> anyhow::Result<()> {
/// let engine = EmbeddingEngine::from_file("models/all-MiniLM-L6-v2.onnx").await?;
///
/// let embeddings = engine
///     .embed(&["Formal state verification".to_string()])
///     .await?;
///
/// assert_eq!(embeddings[0].len(), 384);
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct EmbeddingEngine {
    session: Arc<Session>,
}

impl EmbeddingEngine {
    /// Loads an ONNX model from `model_path` and prepares an inference session.
    ///
    /// Model loading is performed on a blocking thread via
    /// `tokio::task::spawn_blocking` to avoid stalling the async runtime.
    ///
    /// # Errors
    ///
    /// Returns an error if the model file cannot be read or if ORT fails to
    /// parse/optimise the graph.
    #[tracing::instrument(name = "embedding.load", skip_all, fields(path = %model_path.as_ref().display()))]
    pub async fn from_file(model_path: impl AsRef<Path>) -> Result<Self> {
        let path = model_path.as_ref().to_owned();

        let session = tokio::task::spawn_blocking(move || -> Result<Session> {
            Session::builder()
                .context("initialising ORT session builder")?
                .with_optimization_level(GraphOptimizationLevel::Level3)
                .context("setting optimisation level")?
                .with_intra_threads(
                    std::thread::available_parallelism()
                        .map(|n| n.get())
                        .unwrap_or(4),
                )
                .context("setting intra-op thread count")?
                .commit_from_file(&path)
                .with_context(|| format!("loading ONNX model from {}", path.display()))
        })
        .await??;

        tracing::info!("ONNX embedding model loaded successfully");
        Ok(Self { session: Arc::new(session) })
    }

    /// Computes dense embedding vectors for a batch of text inputs.
    ///
    /// Returns one `Vec<f32>` per input string, where each vector has
    /// [`DEFAULT_EMBEDDING_DIM`] dimensions (or the model's actual output
    /// dimension if different).
    ///
    /// # Production Note
    ///
    /// This stub returns zero vectors. To complete the pipeline:
    /// 1. Tokenise each string using the `tokenizers` crate.
    /// 2. Build `input_ids` / `attention_mask` Arrow tensors.
    /// 3. Run `self.session.run(inputs)` and extract the pooled output tensor.
    ///
    /// # Errors
    ///
    /// Propagates ORT inference errors.
    #[tracing::instrument(
        name = "embedding.embed",
        skip(self, texts),
        fields(batch_size = texts.len())
    )]
    pub async fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        let _session = self.session.clone();
        let count = texts.len();

        tokio::task::spawn_blocking(move || -> Result<Vec<Vec<f32>>> {
            // ── TODO: wire in tokenizer and real ORT inference ────────────────
            // let tokenized = tokenizer.encode_batch(texts, true)?;
            // let input_ids = build_tensor(&tokenized.input_ids)?;
            // let outputs = session.run(ort::inputs!["input_ids" => input_ids]?)?;
            // extract_pooled_output(&outputs)
            // ─────────────────────────────────────────────────────────────────
            tracing::warn!(
                batch_size = count,
                "embedding.embed: tokenizer not wired — returning zero vectors"
            );
            Ok(vec![vec![0.0f32; DEFAULT_EMBEDDING_DIM]; count])
        })
        .await?
    }
}
