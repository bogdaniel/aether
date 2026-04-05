//! OpenTelemetry and `tracing` initialisation for the Aether engine.
//!
//! This module provides a single entry-point, [`init_telemetry`], that wires
//! up `tracing-subscriber` with structured JSON output and — when the `"otlp"`
//! feature is enabled and an endpoint is configured — an OTLP gRPC exporter
//! compatible with Jaeger, Honeycomb, and any OpenTelemetry Collector.
//!
//! # Usage
//!
//! ```no_run
//! use aether::infrastructure::telemetry::{TelemetryConfig, init_telemetry};
//!
//! # fn main() -> anyhow::Result<()> {
//! let _guard = init_telemetry(TelemetryConfig {
//!     service_name:  "aether-worker".to_string(),
//!     otlp_endpoint: Some("http://localhost:4317".to_string()),
//!     log_filter:    "aether=debug,info".to_string(),
//! })?;
//! // _guard is dropped at the end of `main`, flushing any pending spans.
//! # Ok(())
//! # }
//! ```

use anyhow::Result;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

/// Configuration for the telemetry subsystem.
#[derive(Debug, Clone)]
pub struct TelemetryConfig {
    /// `service.name` resource attribute reported in every trace span.
    pub service_name: String,
    /// OTLP gRPC collector endpoint (e.g., `http://localhost:4317`).
    ///
    /// When `None`, traces are written to stdout as structured JSON only.
    /// Only used when the `"otlp"` feature is enabled.
    pub otlp_endpoint: Option<String>,
    /// `EnvFilter` directive string (e.g., `"aether=debug,warn"`).
    ///
    /// Overridden by the `RUST_LOG` environment variable if set.
    pub log_filter: String,
}

impl Default for TelemetryConfig {
    fn default() -> Self {
        Self {
            service_name:  "aether".to_string(),
            otlp_endpoint: None,
            log_filter:    "aether=debug,info".to_string(),
        }
    }
}

/// RAII guard that shuts down the OpenTelemetry pipeline on drop.
///
/// Dropping this value flushes any in-flight spans to the exporter before the
/// process exits. **Do not drop this guard early** unless you intend to stop
/// exporting traces.
#[must_use = "dropping TelemetryGuard shuts down the OpenTelemetry pipeline"]
pub struct TelemetryGuard {
    /// Indicates whether an OTLP pipeline was installed.
    #[allow(dead_code)]
    otlp_active: bool,
}

impl Drop for TelemetryGuard {
    fn drop(&mut self) {
        #[cfg(feature = "otlp")]
        if self.otlp_active {
            opentelemetry::global::shutdown_tracer_provider();
        }
    }
}

/// Initialises the global tracing subscriber.
///
/// Must be called exactly once per process. Subsequent calls will return an
/// error from `try_init`.
///
/// # Feature: `otlp`
///
/// When compiled with the `"otlp"` feature (enabled by default) **and**
/// `config.otlp_endpoint` is `Some`, installs a batch OTLP/gRPC span exporter
/// that ships traces to the configured collector.
///
/// # Errors
///
/// Returns an error if the subscriber has already been installed or if the
/// OTLP pipeline cannot be established.
pub fn init_telemetry(config: TelemetryConfig) -> Result<TelemetryGuard> {
    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(&config.log_filter));

    let fmt_layer = tracing_subscriber::fmt::layer()
        .json()
        .with_target(true)
        .with_thread_ids(true)
        .with_file(true)
        .with_line_number(true);

    // ── OTLP path (feature-gated) ─────────────────────────────────────────────
    #[cfg(feature = "otlp")]
    if let Some(ref endpoint) = config.otlp_endpoint {
        use opentelemetry::KeyValue;
        use opentelemetry_otlp::WithExportConfig;
        use opentelemetry_sdk::{runtime::Tokio, trace as sdktrace, Resource};

        let resource = Resource::new(vec![KeyValue::new(
            opentelemetry_semantic_conventions::resource::SERVICE_NAME,
            config.service_name.clone(),
        )]);

        let tracer = opentelemetry_otlp::new_pipeline()
            .tracing()
            .with_exporter(
                opentelemetry_otlp::new_exporter()
                    .tonic()
                    .with_endpoint(endpoint.clone()),
            )
            .with_trace_config(sdktrace::config().with_resource(resource))
            .install_batch(Tokio)?;

        let otel_layer = tracing_opentelemetry::layer().with_tracer(tracer);

        tracing_subscriber::registry()
            .with(env_filter)
            .with(fmt_layer)
            .with(otel_layer)
            .try_init()?;

        tracing::info!(
            endpoint = %endpoint,
            service  = %config.service_name,
            "OTLP trace exporter initialised"
        );
        return Ok(TelemetryGuard { otlp_active: true });
    }

    // ── Stdout-only fallback ──────────────────────────────────────────────────
    tracing_subscriber::registry()
        .with(env_filter)
        .with(fmt_layer)
        .try_init()?;

    tracing::debug!(service = %config.service_name, "stdout-only telemetry initialised");
    Ok(TelemetryGuard { otlp_active: false })
}
