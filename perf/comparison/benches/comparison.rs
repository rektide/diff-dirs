use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use diff_dirs_perf_comparison::{
    cases,
    config::{Coverage, Inspection, RunSpec, SourceMode},
    diagnostics::Recorder,
    inspect::Prepared,
    oracle,
    recipes::Recipe,
};
use diff_dirs_perf_fixture::{Plan, verify};
use diff_dirs_tree_inspect::*;
use diff_dirs_tree_observe::{
    file::Observed,
    layout::{LayoutCursor, LayoutEncoder, LayoutPage, RawExtent},
};
use std::{hint::black_box, path::Path};
use xxhash_rust::xxh3::Xxh3;

fn stat_input<'a>(a: &'a std::fs::Metadata, b: &'a std::fs::Metadata) -> ComparisonInput<'a> {
    let side = |m: &'a std::fs::Metadata| SideFacts {
        comparison: Available::NotRequested,
        early: EarlyFacts::from_acquired_metadata(m),
        kind: Kind::File,
        origin: FactOrigin::AcquiredMetadata,
        attributes: Available::Present(m),
        literal_link: Available::NotRequested,
    };
    ComparisonInput {
        shape: Shape {
            source: SourceObservation::Observed(Available::Present(Kind::File)),
            target: Some(Kind::File),
        },
        facts: EntryFacts {
            terminal_comparison: Available::NotRequested,
            paired_comparison: Available::NotRequested,
            source: Some(side(a)),
            target: Some(side(b)),
        },
        source_path: Path::new("acquired-stat-a"),
        target_path: Path::new("acquired-stat-b"),
    }
}
/// Only public production cursor/encoder plus the selected hash library. This
/// synthetic kernel excludes FIEMAP, binding, cache/reuse and inspector scheduling.
fn encode(raw: &[RawExtent], end: u64) -> u128 {
    let mut cursor = LayoutCursor::default();
    let mut hash = Xxh3::new();
    let mut encoder = LayoutEncoder::new(end, |b| hash.update(b));
    loop {
        let observed = cursor
            .next(end, |start, _| {
                Ok::<_, std::convert::Infallible>(Observed::Ready(LayoutPage {
                    extents: raw
                        .iter()
                        .copied()
                        .filter(|e| e.logical + e.length > start && e.logical < end)
                        .take(256)
                        .collect(),
                }))
            })
            .unwrap();
        match observed {
            Observed::Ready(Some(run)) => assert!(encoder.push(run, |b| hash.update(b))),
            Observed::Ready(None) => break,
            other => panic!("unexpected synthetic kernel capability: {other:?}"),
        }
    }
    assert!(encoder.finish(|b| hash.update(b)));
    hash.digest128()
}
fn kernels(c: &mut Criterion) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let a = std::fs::metadata(root.join("Cargo.toml")).unwrap();
    let b = std::fs::metadata(root.join("src/lib.rs")).unwrap();
    assert_ne!(a.len(), b.len());
    let mut group = c.benchmark_group("kernels/acquired-stat");
    for name in ["stat-size", "stat", "stat-mode"] {
        let comparator = RecipeComparator::new(Recipe::alias(name).unwrap().core().unwrap());
        for (case, target, wanted) in [
            ("equal", &a, Comparison::Equal),
            ("size-reject", &b, Comparison::Different),
        ] {
            assert_eq!(comparator.compare(stat_input(&a, target)).unwrap(), wanted);
            group.bench_function(BenchmarkId::new(name, case), |bench| {
                bench.iter(|| {
                    black_box(
                        comparator
                            .compare(black_box(stat_input(&a, target)))
                            .unwrap(),
                    )
                })
            });
        }
    }
    group.finish();
    let whole = vec![RawExtent::new(0, 1048576, 1048576, 1)];
    let split = (0..128u64)
        .map(|i| {
            RawExtent::new(
                i * 8192,
                1048576 + i * 8192,
                8192,
                if i == 127 { 1 } else { 0x2000 },
            )
        })
        .collect::<Vec<_>>();
    let early = vec![
        RawExtent::new(0, 2097152, 4096, 0),
        RawExtent::new(4096, 1052672, 1044480, 1),
    ];
    let late = vec![
        RawExtent::new(0, 1048576, 1044480, 0),
        RawExtent::new(1044480, 3145728, 4096, 1),
    ];
    let holes = vec![
        RawExtent::new(4096, 1052672, 4096, 0),
        RawExtent::new(16384, 1064960, 8192, 1),
    ];
    assert_eq!(encode(&whole, 1048576), encode(&split, 1048576));
    assert_ne!(encode(&whole, 1048576), encode(&early, 1048576));
    assert_ne!(encode(&whole, 1048576), encode(&late, 1048576));
    assert_eq!(encode(&whole, 16384), encode(&late, 16384));
    let mut group = c.benchmark_group("kernels/production-layout-cursor-encoder-xxh3");
    for (name, raw) in [
        ("equal-coalesced", &whole),
        ("split-shared-128", &split),
        ("early-different", &early),
        ("late-different", &late),
        ("holes", &holes),
    ] {
        for end in [16384, 32768, 1048576] {
            // Denominator is logical coverage, not physical I/O or actual CPU
            // bytes; no Throughput::Bytes fiction for a sparse extent stream.
            group.bench_function(BenchmarkId::new(name, end), |bench| {
                bench.iter(|| black_box(encode(black_box(raw), black_box(end))))
            });
        }
    }
    group.finish();
}
fn real(c: &mut Criterion) {
    let Some(root) = std::env::var_os("DIFF_DIRS_BENCH_FIXTURE") else {
        eprintln!(
            "CAPABILITY SKIP: warm-file/inspector groups require explicit DIFF_DIRS_BENCH_FIXTURE; no substitute buffer generator"
        );
        return;
    };
    let root = Path::new(&root);
    let ready = verify(root).expect("immutable Ready fixture");
    eprintln!(
        "CRITERION_FIXTURE {}",
        serde_json::json!({"ready_identity":ready.identity().unwrap(),"plan_sha256":ready.plan_sha256,"root":ready.root})
    );
    let plan = Plan::read(&ready.root.join("plan.json")).unwrap();
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap();
    let selection = cases::select(&ready.root, &plan).unwrap();
    eprintln!(
        "CRITERION_CASES {}",
        serde_json::to_string(&selection).unwrap()
    );
    for reason in &selection.skipped {
        eprintln!("CAPABILITY SKIP: {reason}");
    }
    let mut group = c.benchmark_group(cases::EXACT_GROUP);
    for case in selection.cases {
        for method in [
            "content-full",
            cases::SAMPLED_16K,
            "content-sampled-32k",
            "content-exact",
        ] {
            let spec = cases::exact_run(&case, method).unwrap();
            let p = Prepared::new(&ready.root, &ready, &spec, None).unwrap();
            let inputs = p.inputs().unwrap();
            let validation = p.run(&Recorder::new(0).unwrap(), &pool).unwrap();
            assert!(
                oracle::validate(&p, None, &validation.outcomes)
                    .unwrap()
                    .valid
            );
            cases::validate(&case, &validation.outcomes).unwrap();
            group.bench_function(BenchmarkId::new(method, &case.name), |bench| {
                bench.iter(|| {
                    black_box(
                        p.run_with_inputs(&Recorder::new(0).unwrap(), &pool, &inputs)
                            .unwrap(),
                    )
                })
            });
        }
    }
    group.finish();
    let mut group = c.benchmark_group("inspector/fresh-immediate-session");
    let mut widths = vec![1, plan.destinations.len().min(4)];
    widths.dedup();
    for n in widths {
        for method in [
            "stat",
            "content-full",
            "content-sampled-16k",
            "content-sampled-32k",
        ] {
            let spec = RunSpec {
                recipe: Recipe::alias(method).unwrap(),
                inspection: Inspection::Immediate,
                directory: String::new(),
                destination_ids: plan
                    .destinations
                    .iter()
                    .take(n)
                    .map(|d| d.id.clone())
                    .collect(),
                source_mode: SourceMode::Joined,
                coverage: Coverage::Union,
                threads: 0,
                max_outcomes: 10000,
                max_outcome_bytes: 4 * 1024 * 1024,
            };
            let p = Prepared::new(&ready.root, &ready, &spec, None).unwrap();
            let inputs = p.inputs().unwrap();
            let validation = p.run(&Recorder::new(0).unwrap(), &pool).unwrap();
            assert!(
                oracle::validate(&p, None, &validation.outcomes)
                    .unwrap()
                    .valid
            );
            group.bench_function(BenchmarkId::new(method, n), |bench| {
                bench.iter(|| {
                    black_box(
                        p.run_with_inputs(&Recorder::new(0).unwrap(), &pool, &inputs)
                            .unwrap(),
                    )
                })
            });
        }
    }
    group.finish();
    enumerated(c, &ready, &plan);
    assert_eq!(
        verify(&ready.root).unwrap().identity().unwrap(),
        ready.identity().unwrap()
    );
}

fn enumerated(c: &mut Criterion, ready: &diff_dirs_perf_fixture::Ready, plan: &Plan) {
    if !["d0", "d1"]
        .iter()
        .all(|id| plan.destinations.iter().any(|d| d.id == *id))
    {
        eprintln!("CAPABILITY SKIP: {}", cases::NO_WIDE_GROUP);
        return;
    }
    let mut group = c.benchmark_group(cases::ENUMERATED_GROUP);
    for (label, threads) in cases::ENUMERATED_CASES {
        let spec = cases::enumerated_run(threads).unwrap();
        let p = Prepared::new(&ready.root, ready, &spec, None).unwrap();
        let Some(wide) = cases::wide_group(&p) else {
            eprintln!("CAPABILITY SKIP: {}", cases::NO_WIDE_GROUP);
            break;
        };
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads.max(1))
            .build()
            .unwrap();
        let inputs = p.inputs().unwrap();
        let validation = p
            .run_with_inputs(&Recorder::new(threads).unwrap(), &pool, &inputs)
            .unwrap();
        assert!(
            oracle::validate(&p, None, &validation.outcomes)
                .unwrap()
                .valid
        );
        eprintln!(
            "CRITERION_ENUMERATED_CASE {}",
            serde_json::json!({
                "id": format!("{}/{label}", cases::ENUMERATED_GROUP), "run_id": spec.identity().unwrap(), "run": spec, "wide_group": wide,
            })
        );
        group.bench_function(BenchmarkId::from_parameter(label), |bench| {
            bench.iter(|| {
                black_box(
                    p.run_with_inputs(&Recorder::new(threads).unwrap(), &pool, &inputs)
                        .unwrap(),
                )
            })
        });
    }
    group.finish();
}
// Runtime refusal is deliberate: --all-features checks must still compile this
// target, while executing an instrumented artifact must not masquerade as timing.
#[allow(clippy::assertions_on_constants)]
fn benches(c: &mut Criterion) {
    diff_dirs_perf_comparison::require_no_profile_instrumentation()
        .expect("Criterion timing requires a feature-off artifact");
    assert!(
        !cfg!(feature = "phase-diagnostics"),
        "Criterion timing must use a feature-off artifact; native diagnostics are separate"
    );
    let _lock = diff_dirs_perf_runner::host_lock()
        .expect("cooperative benchmark host lock; do not overlap builds/tests/campaigns");
    let recipes = [
        "stat",
        "stat-size",
        "stat-mode",
        "content-full",
        "content-sampled-16k",
        "content-sampled-32k",
        "content-exact",
        "layout-full",
        "layout-sampled-16k",
        "layout-sampled-32k",
        "layout-direct",
    ]
    .into_iter()
    .map(|name| {
        let r = Recipe::alias(name).unwrap();
        (
            name.to_string(),
            serde_json::json!({"descriptor":r,"identity":r.identity().unwrap(),"id":r.id().unwrap()}),
        )
    })
    .collect::<serde_json::Map<_, _>>();
    eprintln!(
        "CRITERION_BUILD {}",
        serde_json::json!({"compiled_inputs":diff_dirs_perf_comparison::compiled_inputs().unwrap(),
        "binary_sha256":diff_dirs_perf_runner::artifacts::sha256(&std::env::current_exe().unwrap()).unwrap(),"criterion":"0.8.2","recipes":recipes})
    );
    kernels(c);
    real(c);
}
criterion_group!(comparison, benches);
criterion_main!(comparison);
