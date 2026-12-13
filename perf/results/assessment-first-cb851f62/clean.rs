use diff_dirs_transfer_sync::{CopyPolicy, MirrorEffectPolicy, Progress, ScopeOptions, StreamLaneSpec, SyncStream, SyncStreamConfig, mirror};
use diff_dirs_tree_compare::LaneOutcome;
use diff_dirs_tree_inspect::observation::ObserveAll;
use std::{
    fs,
    path::Path,
    time::{Duration, Instant, SystemTime},
};

#[cfg(feature = "measure")]
mod measure {
    use std::{
        alloc::{GlobalAlloc, Layout, System},
        sync::atomic::{AtomicUsize, Ordering::Relaxed},
    };
    struct Count;
    static LIVE: AtomicUsize = AtomicUsize::new(0);
    static PEAK: AtomicUsize = AtomicUsize::new(0);
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    static BYTES: AtomicUsize = AtomicUsize::new(0);
    fn add(n: usize) {
        COUNT.fetch_add(1, Relaxed);
        BYTES.fetch_add(n, Relaxed);
        let old = LIVE.fetch_add(n, Relaxed);
        PEAK.fetch_max(old + n, Relaxed);
    }
    unsafe impl GlobalAlloc for Count {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            let p = unsafe { System.alloc(l) };
            if !p.is_null() {
                add(l.size());
            }
            p
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            LIVE.fetch_sub(l.size(), Relaxed);
            unsafe { System.dealloc(p, l) }
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
            let q = unsafe { System.realloc(p, l, n) };
            if !q.is_null() {
                LIVE.fetch_sub(l.size(), Relaxed);
                add(n);
            }
            q
        }
    }
    #[global_allocator]
    static ALLOC: Count = Count;
    pub fn start() -> usize {
        let live = LIVE.load(Relaxed);
        PEAK.store(live, Relaxed);
        COUNT.store(0, Relaxed);
        BYTES.store(0, Relaxed);
        live
    }
    pub fn end(start: usize) -> (usize, usize, usize) {
        (COUNT.load(Relaxed), BYTES.load(Relaxed), PEAK.load(Relaxed) - start)
    }
}
fn run(mode: usize, s: &Path, a: &Path, b: &Path, dirs: usize) {
    let stream = |targets: &[&Path]| {
        let lanes = targets
            .iter()
            .map(|t| {
                StreamLaneSpec::writer(
                    t,
                    ScopeOptions {
                        copy_policy: CopyPolicy::ReflinkRequired,
                        ..Default::default()
                    },
                )
            })
            .collect();
        let r = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            s,
            lanes,
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(r.metrics.observation.donor_listings as usize, dirs + 1);
        assert_eq!(r.metrics.observation.donor_metadata_acquisitions as usize, dirs + 8192);
        for l in &r.lanes {
            assert_eq!(l.outcome, LaneOutcome::Completed);
            assert_eq!(l.accounting.progress, Progress::default());
            assert_eq!(l.finishes.len(), dirs + 1);
        }
        std::hint::black_box(r);
    };
    match mode {
        0 => {
            let r = mirror(s, a, CopyPolicy::ReflinkRequired).unwrap();
            assert_eq!(r.completed, Progress::default());
            assert!(r.observed.as_ref().unwrap().is_clean());
            std::hint::black_box(r);
        }
        1 => stream(&[a]),
        2 => stream(&[a, b]),
        _ => {
            stream(&[a]);
            stream(&[b]);
        }
    }
}
fn main() {
    for dirs in [1, 1024] {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let [s, a, b] = ["s", "a", "b"].map(|n| temp.path().join(n));
        for root in [&s, &a, &b] {
            for i in 0..dirs {
                let dir = root.join(format!("pkg-{i:04}"));
                fs::create_dir_all(&dir).unwrap();
                for j in 0..8192 / dirs {
                    let f = fs::File::create(dir.join(format!("file-{j:04}"))).unwrap();
                    f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_750_000_000)).unwrap();
                }
            }
        }
        for m in 0..4 {
            run(m, &s, &a, &b, dirs);
        }
        for r in 0..if cfg!(feature = "measure") { 2 } else { 12 } {
            for i in 0..4 {
                let m = (r + i) % 4;
                #[cfg(feature = "measure")]
                let start = measure::start();
                let before = Instant::now();
                run(m, &s, &a, &b, dirs);
                let us = before.elapsed().as_micros();
                #[cfg(feature = "measure")]
                let counts = measure::end(start);
                #[cfg(not(feature = "measure"))]
                let counts = (0, 0, 0);
                println!("{dirs},{r},{m},{us},{},{},{}", counts.0, counts.1, counts.2);
            }
        }
    }
}
