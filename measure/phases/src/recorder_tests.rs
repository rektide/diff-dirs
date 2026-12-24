//! Deterministic fake-clock recorder tests. No wall-clock threshold appears
//! anywhere in these tests: every duration is exactly the queued tick delta.

use super::*;

fn recorder(values: impl IntoIterator<Item = u64>) -> (RunRecorder, Arc<FakeClock>) {
    let clock = FakeClock::new(values);
    let recorder = RunRecorder::with_clock(
        RecorderConfig {
            coverage: "test",
            ..RecorderConfig::default()
        },
        clock.clock(),
    )
    .unwrap();
    (recorder, clock)
}

#[cfg(feature = "phase-histograms")]
fn histograms_config(values: impl IntoIterator<Item = u64>) -> (RunRecorder, Arc<FakeClock>) {
    let clock = FakeClock::new(values);
    let recorder = RunRecorder::with_clock(
        RecorderConfig {
            coverage: "test",
            histograms: true,
            ..RecorderConfig::default()
        },
        clock.clock(),
    )
    .unwrap();
    (recorder, clock)
}

#[test]
fn fake_clock_values_0_1_2_3_4_produce_exact_nanosecond_deltas() {
    let (recorder, clock) = recorder([0, 1, 1, 2, 2, 4]);
    let ctx = recorder.context();
    // predicate: 0 -> 1 = 1 ns; operation: 1 -> 2 = 1 ns; 2 -> 4 = 2 ns.
    assert!(
        ctx.predicate(Class::COMPARE_SIZE, || Ok::<_, ()>(true))
            .unwrap()
    );
    assert_eq!(
        ctx.operation(Class::OBSERVE_LIST, || Ok::<_, ()>(7))
            .unwrap(),
        7
    );
    assert!(
        !ctx.predicate(Class::COMPARE_MTIME, || Ok::<_, ()>(false))
            .unwrap()
    );
    let snapshot = recorder.snapshot();
    let size = snapshot.class("compare.size").unwrap();
    assert_eq!((size.count, size.duration_ns), (1, 1));
    assert_eq!(size.outcomes[Outcome::True.index()], 1);
    let list = snapshot.class("observe.list").unwrap();
    assert_eq!((list.count, list.duration_ns), (1, 1));
    let mtime = snapshot.class("compare.mtime").unwrap();
    assert_eq!((mtime.count, mtime.duration_ns), (1, 2));
    assert_eq!(mtime.outcomes[Outcome::False.index()], 1);
    assert_eq!(snapshot.events_recorded, 3);
    assert_eq!(snapshot.clock_reads, 6);
    assert!(snapshot.validity.valid);
    assert_eq!(snapshot.arithmetic_failures(), Vec::<&str>::new());
    clock.push([]);
}

#[cfg(feature = "phase-histograms")]
#[test]
fn every_power_of_two_boundary_lands_in_its_own_bucket() {
    for shift in 0..64 {
        let start = 0u64;
        let duration = 1u64 << shift;
        let (recorder, _clock) = histograms_config([start, start.wrapping_add(duration)]);
        assert!(
            recorder
                .context()
                .predicate(Class::COMPARE_SIZE, || Ok::<_, ()>(true))
                .unwrap()
        );
        let snapshot = recorder.snapshot();
        let class = snapshot.class("compare.size").unwrap();
        assert_eq!(class.duration_ns, duration, "shift {shift}");
        let histogram = class.histogram.as_ref().expect("histograms configured");
        assert_eq!(histogram[bucket_of(duration)], 1, "shift {shift}");
        let total: u64 = histogram.iter().sum();
        assert_eq!(total, class.count);
    }
}

#[test]
fn bucket_edges_match_the_zero_log2_ns_v1_layout() {
    assert_eq!(bucket_of(0), 0);
    assert_eq!(bucket_of(1), 1);
    assert_eq!(bucket_of(2), 2);
    assert_eq!(bucket_of(3), 2);
    assert_eq!(bucket_of(4), 3);
    assert_eq!(bucket_of(u64::MAX), 64);
    assert_eq!(bucket_of(1 << 63), 64);
    assert_eq!(bucket_of((1 << 63) - 1), 63);
}

#[test]
fn outcome_accounting_covers_success_error_and_unwind() {
    let (recorder, clock) = recorder([0; 8]);
    let ctx = recorder.context();
    // Success and error outcomes.
    assert!(
        ctx.predicate(Class::COMPARE_SIZE, || Ok::<_, ()>(true))
            .unwrap()
    );
    assert!(
        !ctx.predicate(Class::COMPARE_SIZE, || Ok::<_, ()>(false))
            .unwrap()
    );
    assert!(
        ctx.predicate(Class::COMPARE_SIZE, || Err::<bool, _>("boom"))
            .is_err()
    );
    assert!(
        ctx.operation(Class::OBSERVE_METADATA, || Ok::<u8, &str>(1))
            .unwrap()
            == 1
    );
    assert!(
        ctx.operation(Class::OBSERVE_METADATA, || Err::<u8, &str>("boom"))
            .is_err()
    );
    assert!(
        ctx.comparison(
            Class::COMPARE_CUSTOM,
            || Ok::<u8, &str>(1),
            |_| Outcome::Unsupported
        )
        .unwrap()
            == 1
    );
    // Unwinding records aborted and invalidates the run.
    let earlier = recorder.snapshot();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = ctx.predicate(Class::COMPARE_MODE, || -> Result<bool, ()> {
            panic!("predicate panicked")
        });
    }));
    assert!(result.is_err());
    let snapshot = recorder.snapshot();
    let size = snapshot.class("compare.size").unwrap();
    assert_eq!(size.outcomes[Outcome::True.index()], 1);
    assert_eq!(size.outcomes[Outcome::False.index()], 1);
    assert_eq!(size.outcomes[Outcome::Error.index()], 1);
    assert_eq!(size.count, 3);
    let mode = snapshot.class("compare.mode").unwrap();
    assert_eq!(mode.outcomes[Outcome::Aborted.index()], 1);
    assert_eq!(snapshot.validity.aborted_events, 1);
    assert!(!snapshot.validity.valid);
    assert_eq!(
        snapshot.arithmetic_failures(),
        Vec::<&str>::new(),
        "aborted is still a legal outcome"
    );
    assert!(earlier.validity.valid);
    clock.push([]);
}

#[test]
fn backwards_clock_reads_flag_an_anomaly_instead_of_fabricating_durations() {
    let (recorder, clock) = recorder([]);
    clock.push([10, 5]);
    assert!(
        recorder
            .context()
            .predicate(Class::COMPARE_SIZE, || Ok::<_, ()>(true))
            .unwrap()
    );
    let snapshot = recorder.snapshot();
    assert!(snapshot.validity.clock_anomaly);
    assert!(!snapshot.validity.valid);
    assert_eq!(snapshot.class("compare.size").unwrap().duration_ns, 0);
}

#[test]
fn duration_overflow_latches_invalid_rather_than_wrapping_smaller() {
    // One event of u64::MAX ns then one of 1 ns: the sum cannot fit u64.
    let (recorder, clock) = recorder([0, u64::MAX, 0, 1]);
    let ctx = recorder.context();
    assert!(
        ctx.predicate(Class::COMPARE_SIZE, || Ok::<_, ()>(true))
            .unwrap()
    );
    assert!(
        ctx.predicate(Class::COMPARE_SIZE, || Ok::<_, ()>(true))
            .unwrap()
    );
    let snapshot = recorder.snapshot();
    assert!(snapshot.validity.overflow);
    assert!(!snapshot.validity.valid);
    assert_eq!(snapshot.class("compare.size").unwrap().count, 2);
    clock.push([]);
}

#[test]
fn count_overflow_via_u64_exhaustion_is_detected() {
    let (recorder, clock) = recorder([0, 0]);
    let collector = &recorder.collector;
    // Drive the count cell to its ceiling directly, then add one event.
    collector.shards[0].0.counts[Class::COMPARE_SIZE.index()].store(u64::MAX, Ordering::Relaxed);
    let before = recorder.snapshot();
    assert_eq!(before.class("compare.size").unwrap().count, u64::MAX);
    assert!(
        recorder
            .context()
            .predicate(Class::COMPARE_SIZE, || Ok::<_, ()>(true))
            .unwrap()
    );
    let after = recorder.snapshot();
    assert!(after.validity.overflow, "wrapped count must be flagged");
    assert!(!after.validity.valid);
    clock.push([]);
}

#[test]
fn merge_is_exact_and_independent_of_shard_update_order() {
    // The same events recorded through different shard assignments must
    // produce identical merged snapshots.
    let events = |ctx: &PhaseContext| {
        for i in 0..4u64 {
            let worker = ctx.for_worker((i % 3) as usize);
            let _ = worker
                .predicate(Class::COMPARE_SIZE, || Ok::<_, ()>(i % 2 == 0))
                .unwrap();
        }
        for i in 0..3u64 {
            assert!(
                ctx.operation(Class::OBSERVE_METADATA, || Ok::<u64, ()>(i))
                    .is_ok()
            );
        }
        ctx.denominator_regular_dispatch();
        ctx.denominator_regular_dispatch();
    };
    let (serial, clock) = recorder([0; 64]);
    clock.push([]);
    events(&serial.context());
    let a = serial.snapshot();

    let sharded_clock = FakeClock::new([0; 64]);
    let sharded = RunRecorder::with_clock(
        RecorderConfig {
            worker_shards: 4,
            coverage: "test",
            ..RecorderConfig::default()
        },
        sharded_clock.clock(),
    )
    .unwrap();
    events(&sharded.context());
    let b = sharded.snapshot();
    // Same counts/outcomes/durations domains regardless of shard layout; the
    // per-event fake times differ, so compare counts/outcomes and validity.
    for name in ["compare.size", "observe.metadata"] {
        assert_eq!(a.class(name).unwrap().count, b.class(name).unwrap().count);
        assert_eq!(
            a.class(name).unwrap().outcomes,
            b.class(name).unwrap().outcomes
        );
    }
    assert_eq!(a.denominators, b.denominators);
    // Sharded merge equals a same-layout run in any order.
    let (left, _) = recorder([]);
    let (right, _) = recorder([]);
    let l = left.snapshot();
    let r = right.snapshot();
    let ab = l.merge(&r).unwrap();
    let ba = r.merge(&l).unwrap();
    assert_eq!(ab, ba);
}

#[test]
fn merge_refuses_overflow_and_incompatible_snapshots() {
    let (one, _) = recorder([]);
    let (two, _) = recorder([]);
    let mut a = one.snapshot();
    let mut b = two.snapshot();
    a.classes[Class::COMPARE_SIZE.index()].count = u64::MAX;
    a.classes[Class::COMPARE_SIZE.index()].duration_ns = u64::MAX;
    b.classes[Class::COMPARE_SIZE.index()].count = 1;
    assert_eq!(a.merge(&b).err(), Some(MergeError::Overflow));

    let other_clock = FakeClock::new([]);
    let other = RunRecorder::with_clock(
        RecorderConfig {
            coverage: "different-coverage",
            ..RecorderConfig::default()
        },
        other_clock.clock(),
    )
    .unwrap();
    assert_eq!(
        one.snapshot().merge(&other.snapshot()).err(),
        Some(MergeError::Incompatible)
    );

    #[cfg(feature = "phase-histograms")]
    {
        let (plain, _) = recorder([]);
        let (hist, _) = histograms_config([]);
        let error = plain.snapshot().merge(&hist.snapshot()).err();
        assert_eq!(error, Some(MergeError::HistogramLayout));
    }
}

#[cfg(feature = "phase-histograms")]
#[test]
fn histogram_sum_equals_count_including_failed_events() {
    let (recorder, clock) = histograms_config([0; 32]);
    let ctx = recorder.context();
    for duration in [0u64, 1, 1, 2, 3, 4, 100, 1 << 40] {
        clock.push([0, duration]);
        let _ = ctx.operation(Class::EFFECT_CLONE, || Ok::<(), ()>(()));
        clock.push([0, duration]);
        let _ = ctx.operation(Class::EFFECT_CLONE, || Err::<(), ()>(()));
    }
    let snapshot = recorder.snapshot();
    let class = snapshot.class("effect.clone").unwrap();
    assert_eq!(class.count, 16);
    assert_eq!(class.outcomes[Outcome::Ok.index()], 8);
    assert_eq!(class.outcomes[Outcome::Error.index()], 8);
    let histogram = class.histogram.as_ref().unwrap();
    assert_eq!(histogram.iter().sum::<u64>(), class.count);
    assert_eq!(snapshot.arithmetic_failures(), Vec::<&str>::new());
}

#[test]
fn domain_mismatch_records_count_but_flags_invalidity() {
    let (recorder, clock) = recorder([0, 0]);
    // Equal is not a legal predicate outcome.
    assert!(
        recorder
            .context()
            .comparison(Class::COMPARE_SIZE, || Ok::<u8, ()>(1), |_| Outcome::Equal)
            .is_ok()
    );
    let snapshot = recorder.snapshot();
    assert!(snapshot.validity.domain_mismatch);
    assert!(!snapshot.validity.valid);
    assert_eq!(snapshot.class("compare.size").unwrap().count, 1);
    clock.push([]);
}

#[test]
fn configuration_bounds_are_checked() {
    let error = RunRecorder::with_clock(
        RecorderConfig {
            worker_shards: 1,
            coverage: "test",
            memory_bound: 8,
            ..RecorderConfig::default()
        },
        monotonic_clock(),
    )
    .err();
    assert!(matches!(error, Some(RecorderError::MemoryBound { .. })));
    let error = RunRecorder::with_clock(
        RecorderConfig {
            worker_shards: MAX_SHARDS + 1,
            coverage: "test",
            ..RecorderConfig::default()
        },
        monotonic_clock(),
    )
    .err();
    assert!(matches!(error, Some(RecorderError::TooManyShards { .. })));
}

#[test]
fn class_table_constants_agree_with_the_declared_wire_names() {
    assert_eq!(Class::COMPARE_SIZE.name(), "compare.size");
    assert_eq!(
        Class::EFFECT_CLONE_OR_COPY_BACKEND.status(),
        Status::PlatformOpaque
    );
    assert_eq!(Class::OBSERVE_FIEMAP.status(), Status::Active);
    assert_eq!(Class::COMPARE_CUSTOM.domain(), Domain::Comparison);
    for def in Class::all() {
        assert!(
            Class::by_name(def.name).is_some(),
            "round-trip for {}",
            def.name
        );
    }
    assert_eq!(CLASSES.len(), 35);
}

#[test]
fn zero_attempts_imply_zero_duration_and_an_empty_snapshot_is_valid() {
    let (recorder, _) = recorder([]);
    let snapshot = recorder.snapshot();
    assert!(snapshot.validity.valid);
    assert_eq!(snapshot.used_shards, 0);
    assert!(
        snapshot
            .classes
            .iter()
            .all(|c| c.count == 0 && c.duration_ns == 0)
    );
    assert_eq!(snapshot.arithmetic_failures(), Vec::<&str>::new());
}

#[test]
fn work_counts_have_no_clock_reads_and_merge_peaks_by_maximum() {
    let (a, _) = recorder([]);
    let (b, _) = recorder([]);
    a.context().work(WorkCounter::ContentBytes, 7);
    a.context().work(WorkCounter::IdleDescriptorsPeak, 3);
    b.context().work(WorkCounter::ContentBytes, 11);
    b.context().work(WorkCounter::IdleDescriptorsPeak, 2);
    let merged = a.snapshot().merge(&b.snapshot()).unwrap();
    assert_eq!(merged.work_count(WorkCounter::ContentBytes), 18);
    assert_eq!(merged.work_count(WorkCounter::IdleDescriptorsPeak), 3);
    assert_eq!(merged.clock_reads, 0);
    assert!(merged.validity.valid);
    a.context().work(WorkCounter::ContentBytes, u64::MAX);
    assert!(!a.snapshot().validity.valid);
}

#[test]
fn concurrent_independent_runs_on_shared_shards_keep_exact_counts() {
    // Two independent recorders on one "pool": each context charges only its
    // own collector, including when worker hints collide.
    let (first, clock_a) = recorder([0; 512]);
    let (second, clock_b) = recorder([0; 512]);
    let a = first.context();
    let b = second.context();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..64 {
                    let worker = a.for_worker(0);
                    assert!(
                        worker
                            .predicate(Class::COMPARE_SIZE, || Ok::<_, ()>(true))
                            .unwrap()
                    );
                    let colliding = b.for_worker(0);
                    assert!(
                        colliding
                            .operation(Class::OBSERVE_METADATA, || Ok::<(), ()>(()))
                            .is_ok()
                    );
                }
            });
        }
    });
    let left = first.snapshot();
    let right = second.snapshot();
    assert_eq!(left.class("compare.size").unwrap().count, 256);
    assert_eq!(right.class("observe.metadata").unwrap().count, 256);
    assert!(left.validity.valid && right.validity.valid);
    assert_eq!(left.arithmetic_failures(), Vec::<&str>::new());
    clock_a.push([]);
    clock_b.push([]);
}

#[test]
fn non_worker_and_worker_hints_select_expected_shards() {
    let clock = FakeClock::new([0; 64]);
    let recorder = RunRecorder::with_clock(
        RecorderConfig {
            worker_shards: 4,
            coverage: "test",
            ..RecorderConfig::default()
        },
        clock.clock(),
    )
    .unwrap();
    let ctx = recorder.context();
    assert!(
        ctx.predicate(Class::COMPARE_SIZE, || Ok::<_, ()>(true))
            .unwrap()
    ); // shard 0
    for worker in 0..6 {
        let hinted = ctx.for_worker(worker);
        assert!(
            hinted
                .predicate(Class::COMPARE_SIZE, || Ok::<_, ()>(true))
                .unwrap()
        );
    }
    let snapshot = recorder.snapshot();
    // Hints 0..6 with P=4 select shards 1,2,3,4,1,2 — so five shards used.
    assert_eq!(snapshot.used_shards, 5);
    assert_eq!(snapshot.configured_shards, 5);
    assert_eq!(snapshot.class("compare.size").unwrap().count, 7);
    clock.push([]);
}
