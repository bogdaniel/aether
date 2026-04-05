//! Aether CLI entry-point.
//!
//! Provides a `clap`-derive CLI for the three primary commands:
//! `create`, `list`, and `transition`. The binary wraps the application-layer
//! [`Orchestrator`] and formats output for human consumption.

use anyhow::Result;
use clap::{Parser, Subcommand};

use aether::application::orchestrator::Orchestrator;
use aether::domain::cell::Priority;
use aether::domain::state_machine::CellState;
use aether::infrastructure::{
    storage::CellStore,
    telemetry::{init_telemetry, TelemetryConfig},
};

/// Aether — state orchestration engine for AI agent swarms.
#[derive(Parser, Debug)]
#[command(
    author,
    version,
    about,
    long_about = "Aether is a high-performance state orchestration engine for \
                  AI agent swarms. Cells (units of work) are stored as \
                  content-addressed JSONL and managed through a formally validated \
                  state machine."
)]
struct Cli {
    /// Root directory for the `.aether/` data store.
    #[arg(short, long, default_value = ".", env = "AETHER_DATA_DIR")]
    data_dir: String,

    /// OTLP gRPC collector endpoint for distributed tracing.
    ///
    /// Example: `http://localhost:4317`
    #[arg(long, env = "AETHER_OTLP_ENDPOINT")]
    otlp_endpoint: Option<String>,

    /// Log filter directive (overridden by RUST_LOG).
    #[arg(long, default_value = "aether=info", env = "AETHER_LOG")]
    log_filter: String,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Create a new Cell (unit of work) in the Pending state.
    Create {
        /// Short, descriptive title for this Cell.
        #[arg(short, long)]
        title: String,

        /// Longer description of the work to be done.
        #[arg(short, long, default_value = "")]
        description: String,

        /// Comma-separated classification tags (e.g., `ml,infra,urgent`).
        #[arg(long, value_delimiter = ',', default_value = "")]
        tags: Vec<String>,

        /// Scheduling priority: `low`, `normal`, `high`, or `critical`.
        #[arg(short, long, default_value = "normal")]
        priority: String,
    },

    /// List all Cells in the store with their current state.
    List {
        /// Filter by state: `pending`, `in_progress`, `blocked`, `completed`,
        /// `closed`, or `archived`. Shows all states when omitted.
        #[arg(short, long)]
        state: Option<String>,
    },

    /// Transition a Cell to a new lifecycle state.
    Transition {
        /// Content hash (or unambiguous prefix) of the target Cell.
        #[arg(short, long)]
        hash: String,

        /// Target state: `pending`, `in_progress`, `blocked`, `completed`,
        /// `closed`, or `archived`.
        #[arg(short, long)]
        state: String,

        /// Authority ID required for privileged transitions
        /// (e.g., `agent:supervisor-001`).
        #[arg(short, long)]
        authority: Option<String>,
    },

    /// Assign an agent to a Cell and move it to `InProgress`.
    Assign {
        /// Content hash of the target Cell.
        #[arg(short, long)]
        hash: String,

        /// Agent identifier (e.g., `agent:worker-007`).
        #[arg(short, long)]
        agent: String,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    let _guard = init_telemetry(TelemetryConfig {
        service_name:  "aether-cli".to_string(),
        otlp_endpoint: cli.otlp_endpoint,
        log_filter:    cli.log_filter,
    })?;

    let store = CellStore::new(&cli.data_dir).await?;
    let orch  = Orchestrator::new(store);

    match cli.command {
        Commands::Create { title, description, tags, priority } => {
            let tags: Vec<String> = tags.into_iter().filter(|t| !t.is_empty()).collect();
            let p = parse_priority(&priority);
            let cell = orch.create_cell(title, description, tags, p).await?;

            println!("✓ Cell created");
            println!("  ID       : {}", cell.id());
            println!("  Hash     : {}", cell.content_hash());
            println!("  State    : {}", cell.state());
            println!("  Priority : {}", cell.priority());
        }

        Commands::List { state } => {
            let cells = if let Some(ref s) = state {
                let target = parse_state(s)?;
                orch.list_cells_by_state(target).await?
            } else {
                orch.list_cells().await?
            };

            if cells.is_empty() {
                println!("No cells found.");
            } else {
                println!(
                    "{:<18}  {:<14}  {:<10}  {}",
                    "Hash (prefix)", "State", "Priority", "Title"
                );
                println!("{}", "─".repeat(72));
                for cell in &cells {
                    println!(
                        "{:<18}  {:<14}  {:<10}  {}",
                        &cell.content_hash()[..16],
                        cell.state().to_string(),
                        cell.priority().to_string(),
                        cell.title()
                    );
                }
                println!("\n{} cell(s) listed.", cells.len());
            }
        }

        Commands::Transition { hash, state, authority } => {
            let target = parse_state(&state)?;
            let cell = orch.transition_cell(&hash, target, authority).await?;
            println!(
                "✓ Cell {} transitioned to {}",
                &cell.content_hash()[..16],
                cell.state()
            );
        }

        Commands::Assign { hash, agent } => {
            let cell = orch.assign_cell(&hash, agent.clone()).await?;
            println!(
                "✓ Cell {} assigned to {} (now {})",
                &cell.content_hash()[..16],
                agent,
                cell.state()
            );
        }
    }

    Ok(())
}

// ── Parsers ───────────────────────────────────────────────────────────────────

fn parse_priority(s: &str) -> Priority {
    match s.to_lowercase().as_str() {
        "low"      => Priority::Low,
        "high"     => Priority::High,
        "critical" => Priority::Critical,
        _          => Priority::Normal,
    }
}

fn parse_state(s: &str) -> Result<CellState> {
    match s.to_lowercase().replace('-', "_").as_str() {
        "pending"              => Ok(CellState::Pending),
        "in_progress"
        | "inprogress"
        | "active"            => Ok(CellState::InProgress),
        "blocked"             => Ok(CellState::Blocked),
        "completed" | "done"  => Ok(CellState::Completed),
        "closed"              => Ok(CellState::Closed),
        "archived"            => Ok(CellState::Archived),
        _                     => anyhow::bail!("unknown state `{s}` — valid values: \
                                                pending, in_progress, blocked, completed, \
                                                closed, archived"),
    }
}
