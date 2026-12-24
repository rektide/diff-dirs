use clap::{Parser, Subcommand};
use diff_dirs_perf_fixture::{
    FixtureSpec, Plan, Preset, Result, generate, materialize, verify, write_new, write_record,
};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    about = "Versioned deterministic source-to-many fixtures; reflinks are required, never copied"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Emit an editable spec, not a realized fixture.
    Spec {
        #[arg(long, value_enum, default_value = "tiny")]
        preset: Preset,
        #[arg(long, default_value_t = 1701)]
        seed: u64,
        #[arg(long, default_value_t = 4)]
        destinations: usize,
        #[arg(long)]
        output: PathBuf,
    },
    /// Pure planning; canonical compact JSON + newline, SHA-256 identity.
    Plan {
        #[arg(long, value_enum)]
        preset: Option<Preset>,
        #[arg(long)]
        seed: Option<u64>,
        #[arg(long)]
        destinations: Option<usize>,
        #[arg(long, conflicts_with_all = ["preset", "seed", "destinations"])]
        spec: Option<PathBuf>,
        #[arg(long)]
        output: PathBuf,
        #[arg(long)]
        report: Option<PathBuf>,
    },
    /// Replay an explicit plan into a NEW root on a caller-selected filesystem.
    Materialize {
        #[arg(long)]
        plan: PathBuf,
        #[arg(long)]
        root: PathBuf,
        /// Only write plan/report in a new root; no reflink or ready claim.
        #[arg(long)]
        plan_only: bool,
    },
    /// Full read-only verification, including inode identity and exact recipes.
    Verify { root: PathBuf },
    /// Independent raw Btrfs FIEMAP/SYNC evidence in a NEW directory outside the fixture.
    LayoutCapture {
        root: PathBuf,
        #[arg(long)]
        output: PathBuf,
        #[arg(long)]
        prefix_end: Option<u64>,
        #[arg(long, default_value_t = 256)]
        page_extents: u32,
        #[arg(long, default_value_t = 4096)]
        max_pages: u32,
        #[arg(long, default_value_t = 65536)]
        max_extents: u32,
        #[arg(long, default_value_t = 100000)]
        max_entries: u64,
        #[arg(long, default_value_t = 10000)]
        max_files: u64,
        #[arg(long, default_value_t = 262144)]
        max_total_extents: u64,
    },
}

fn report(plan: &Plan) -> Result<serde_json::Value> {
    Ok(
        serde_json::json!({"schema":"diff-dirs.fixture-plan-report/v1","state":"planned-not-realized",
        "plan_sha256":plan.identity()?,"source":plan.totals,"mutation_write_bytes":plan.mutation_write_bytes,
        "destinations":plan.destinations.iter().map(|d| serde_json::json!({"id":d.id,"profile":d.profile,"quotas":d.quotas,"write_bytes":d.write_bytes})).collect::<Vec<_>>(),
        "physical_layout":"not-determined-by-logical-plan"}),
    )
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Spec {
            preset,
            seed,
            destinations,
            output,
        } => {
            let spec = FixtureSpec::preset(preset, seed, destinations);
            spec.validate()?;
            let path = diff_dirs_perf_runner::fixture::fresh_path(&output)?;
            let mut bytes = serde_json::to_vec_pretty(&spec)?;
            bytes.push(b'\n');
            write_new(&path, &bytes)?;
            println!("{}", path.display());
        }
        Command::Plan {
            preset,
            seed,
            destinations,
            spec,
            output,
            report: report_path,
        } => {
            let spec = match spec {
                Some(path) => serde_json::from_slice(&std::fs::read(path)?)?,
                None => FixtureSpec::preset(
                    preset.unwrap_or(Preset::Tiny),
                    seed.unwrap_or(1701),
                    destinations.unwrap_or(4),
                ),
            };
            let plan = generate(spec)?;
            let path = diff_dirs_perf_runner::fixture::fresh_path(&output)?;
            write_new(&path, &plan.bytes()?)?;
            let summary = report(&plan)?;
            if let Some(path) = report_path {
                write_record(
                    &diff_dirs_perf_runner::fixture::fresh_path(&path)?,
                    &summary,
                )?;
            }
            println!("{}", serde_json::to_string_pretty(&summary)?);
        }
        Command::Materialize {
            plan,
            root,
            plan_only,
        } => {
            let plan = Plan::read(&plan)?;
            if plan_only {
                let root = diff_dirs_perf_runner::fixture::fresh_path(&root)?;
                std::fs::create_dir(&root)?;
                write_new(&root.join("plan.json"), &plan.bytes()?)?;
                write_record(&root.join("report.json"), &report(&plan)?)?;
                println!("planned only (no reflinks exercised): {}", root.display());
            } else {
                let ready = materialize(&plan, &root)?;
                println!("{}", serde_json::to_string_pretty(&ready)?);
            }
        }
        Command::Verify { root } => {
            let ready = verify(&root)?;
            println!("{}", serde_json::to_string_pretty(&ready)?);
        }
        Command::LayoutCapture {
            root,
            output,
            prefix_end,
            page_extents,
            max_pages,
            max_extents,
            max_entries,
            max_files,
            max_total_extents,
        } => {
            use diff_dirs_perf_fixture::layout::{Limits, Scope, inventory};
            let options = inventory::Options {
                scope: prefix_end.map_or(Scope::Full, |end| Scope::Prefix { end }),
                limits: Limits {
                    page_extents,
                    max_pages,
                    max_extents,
                },
                max_entries,
                max_files,
                max_total_extents,
            };
            println!(
                "{}",
                serde_json::to_string_pretty(&inventory::capture(&root, &output, options)?)?
            );
        }
    }
    Ok(())
}
