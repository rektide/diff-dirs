use clap::{Parser, Subcommand};
use diff_dirs_perf_comparison::{
    Result, build, campaign,
    config::{Coverage, Inspection, Matrix, Measurement, Regime, RunSpec, SourceMode},
    recipes::Recipe,
    report, sample,
};
use serde_json::json;
use std::{fs, path::PathBuf};

#[derive(Parser)]
#[command(about = "Read-only production comparison benchmarks; immutable reflink fixtures, predicate-specific independent verification")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}
#[derive(Subcommand)]
enum Commands {
    Sample {
        fixture: PathBuf,
        /// Strict complete run descriptor; exclusive with recipe/scope/destination flags.
        #[arg(long)]
        run: Option<PathBuf>,
        #[arg(long, conflicts_with = "run")]
        recipe: Option<String>,
        #[arg(long, conflicts_with = "run")]
        inspection: Option<String>,
        #[arg(long, value_delimiter = ',', conflicts_with = "run")]
        destinations: Vec<String>,
        #[arg(long, default_value = "", conflicts_with = "run")]
        directory: String,
        #[arg(long, conflicts_with = "run")]
        separate_sessions: bool,
        #[arg(long, conflicts_with = "run")]
        supported_layout: bool,
        #[arg(long, default_value_t = 0, conflicts_with = "run")]
        threads: usize,
        #[arg(long, default_value = "preverified")]
        regime: String,
        #[arg(long)]
        evidence_stem: Option<PathBuf>,
        /// Native campaign parent holds the cooperative host lock throughout.
        #[arg(long, hide = true)]
        parent_lock_held: bool,
    },
    Build {
        repository: PathBuf,
        revision: String,
        output: PathBuf,
        #[arg(long, default_value = "timing")]
        measurement: String,
    },
    Campaign {
        fixture: PathBuf,
        output: PathBuf,
        #[arg(long)]
        build: PathBuf,
        #[arg(long)]
        matrix: PathBuf,
        #[arg(long, default_value_t = 8)]
        blocks: usize,
        #[arg(long, default_value_t = 1701)]
        seed: u64,
        #[arg(long, default_value = "preverified")]
        regime: String,
    },
    Report {
        campaign: PathBuf,
    },
}
fn regime(s: &str) -> Result<Regime> {
    match s {
        "preverified" => Ok(Regime::Preverified),
        "warm-repeat" => Ok(Regime::WarmRepeat),
        _ => Err("regime must be preverified or warm-repeat".into()),
    }
}
fn main() -> Result<()> {
    match Cli::parse().command {
        Commands::Sample {
            fixture,
            run,
            recipe,
            inspection,
            destinations,
            directory,
            separate_sessions,
            supported_layout,
            threads,
            regime: cache,
            evidence_stem,
            parent_lock_held,
        } => {
            let spec = if let Some(path) = run {
                serde_json::from_slice(&fs::read(path)?)?
            } else {
                RunSpec {
                    recipe: Recipe::alias(recipe.as_deref().unwrap_or("stat"))?,
                    inspection: match inspection.as_deref().unwrap_or("enumerated") {
                        "immediate" => Inspection::Immediate,
                        "enumerated" => Inspection::Enumerated,
                        "declared" => Inspection::Declared,
                        _ => return Err("inspection must be immediate, enumerated, or declared".into()),
                    },
                    directory,
                    destination_ids: if destinations.is_empty() { vec!["d0".into()] } else { destinations },
                    source_mode: if separate_sessions {
                        SourceMode::SeparateSessions
                    } else {
                        SourceMode::Joined
                    },
                    coverage: if supported_layout { Coverage::SupportedLayout } else { Coverage::Union },
                    threads,
                    max_outcomes: 1_000_000,
                    max_outcome_bytes: 256 * 1024 * 1024,
                }
            };
            // Do not nest locks in campaign children; standalone runs cooperate too.
            let _lock = if parent_lock_held { None } else { Some(diff_dirs_perf_runner::host_lock()?) };
            let row = sample::observe(&fixture, &spec, regime(&cache)?, evidence_stem.as_deref())?;
            println!("{}", serde_json::to_string(&row)?);
            if !row.validation.valid {
                return Err("comparison disagreed with oracle; emitted row retained".into());
            }
        }
        Commands::Build {
            repository,
            revision,
            output,
            measurement,
        } => build::build(
            &repository,
            &revision,
            &output,
            match measurement.as_str() {
                "timing" => Measurement::Timing,
                "diagnostic" => Measurement::Diagnostic,
                _ => return Err("measurement must be timing or diagnostic".into()),
            },
        )?,
        Commands::Campaign {
            fixture,
            output,
            build,
            matrix,
            blocks,
            seed,
            regime: cache,
        } => {
            let matrix: Matrix = serde_json::from_slice(&fs::read(matrix)?)?;
            if !campaign::campaign(&fixture, &output, &build, &matrix, blocks, seed, regime(&cache)?)? {
                return Err("campaign retained failing attempts; inspect report".into());
            }
            println!("{}", json!({"campaign":output,"passed":true}));
        }
        Commands::Report { campaign } => println!("{}", serde_json::to_string_pretty(&report::retained(&campaign)?)?),
    }
    Ok(())
}
