use diff_dirs_tree_api as dd;
use dd::coordinated::{Bindings, Coordinated, TargetBinding, TargetPolicy};
use std::{fs, num::NonZeroUsize, path::{Path, PathBuf}, time::{Duration, Instant, UNIX_EPOCH}};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const CONTROLS: [&str; 4] = ["pairs-serial", "pairs-frontier-p4", "coordinated-serial", "coordinated-p4"];

fn setup(root: &Path) -> Result<()> {
    fs::create_dir(root)?;
    for shape in ["flat", "sharded"] {
        let root = root.join(shape);
        fs::create_dir(&root)?;
        for name in ["source", "target0", "target1", "target2", "target3"] {
            let tree = root.join(name);
            fs::create_dir(&tree)?;
            for i in 0..4096 {
                let parent = if shape == "flat" { tree.clone() } else {
                    let dir = tree.join(format!("dir-{:04}", i / 16));
                    if i % 16 == 0 { fs::create_dir(&dir)?; }
                    dir
                };
                fs::File::create(parent.join(format!("file-{i:04}")))?
                    .set_modified(UNIX_EPOCH + Duration::new(1_700_000_000, 123_456_789))?;
            }
        }
    }
    Ok(())
}

fn sample(bindings: &Bindings, control: &str, pool: &rayon::ThreadPool) -> Result<(u128, Vec<dd::Summary>)> {
    let visitor = dd::NoVisitor;
    let policies: Vec<_> = bindings.targets.iter().map(|t| TargetPolicy::full(&t.id, &t.policy, &visitor)).collect();
    let start = Instant::now();
    let summaries = if control.starts_with("pairs-") {
        let mut summaries = Vec::new();
        for target in &bindings.targets {
            if control == "pairs-serial" {
                let mut walk = dd::walk(&bindings.source, &target.root)?;
                for diff in walk.by_ref() { return Err(format!("unexpected difference: {:?}", diff?).into()); }
                summaries.push(walk.into_summary());
            } else {
                let mut walk = dd::walk_in_pool(&bindings.source, &target.root, pool,
                    dd::ParallelLimits::new(NonZeroUsize::new(4).unwrap(), 256))?;
                for diff in walk.by_ref() { return Err(format!("unexpected difference: {:?}", diff?).into()); }
                summaries.push(walk.into_summary());
            }
        }
        summaries
    } else {
        let execution = if control == "coordinated-serial" { dd::Execution::Sequential } else { dd::Execution::Parallel };
        let run = || -> Result<Vec<dd::Summary>> {
            let mut walk = Coordinated::new(bindings.clone(), execution)?;
            walk.bind(&policies)?;
            while let Some(group) = walk.next_group(&policies)? {
                for lane in group.outcomes {
                    let compared = lane.outcome?;
                    if !compared.diff.is_empty() { return Err("unexpected coordinated difference".into()); }
                }
            }
            Ok(walk.prefix_summaries().into_iter().map(|(_, s)| s).collect())
        };
        if execution == dd::Execution::Parallel { pool.install(run)? } else { run()? }
    };
    Ok((start.elapsed().as_nanos(), summaries))
}

fn run(root: &Path) -> Result<()> {
    let root = fs::canonicalize(root)?;
    let pool = rayon::ThreadPoolBuilder::new().num_threads(4).build()?;
    println!("shape,targets,round,position,control,elapsed_ns,directories_per_target");
    for shape in ["flat", "sharded"] {
        for n in [1, 4] {
            let root = root.join(shape);
            let bindings = Bindings {
                source: root.join("source"),
                targets: (0..n).map(|i| TargetBinding::full(format!("lane{i}").as_str().into(), root.join(format!("target{i}")), "probe/v1".into())).collect(),
            };
            let expected = sample(&bindings, CONTROLS[0], &pool)?.1;
            assert_eq!(expected.len(), n);
            for s in &expected {
                assert!(s.is_clean());
                assert_eq!(s.examined_directories, if shape == "flat" { 1 } else { 257 });
            }
            for control in &CONTROLS[1..] { assert_eq!(sample(&bindings, control, &pool)?.1, expected); }
            for round in 0..8 {
                for position in 0..4 {
                    let offset = if round < 4 { position } else { 3 - position };
                    let control = CONTROLS[(round % 4 + offset) % 4];
                    let (elapsed, summaries) = sample(&bindings, control, &pool)?;
                    assert_eq!(summaries, expected);
                    println!("{shape},{n},{round},{position},{control},{elapsed},{}", summaries[0].examined_directories);
                }
            }
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [command, root] = args.as_slice() else { return Err("setup|run ROOT".into()); };
    let root = PathBuf::from(root);
    match command.to_str() {
        Some("setup") => setup(&root),
        Some("run") => run(&root),
        _ => Err("setup|run ROOT".into()),
    }
}
