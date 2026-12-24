//! Fixed acquisition order and call-local scratch. No live evidence escapes this
//! module; only the reached compact facts are merged into an entry's runtime.
use crate::acquire::{Acquire, AcquisitionCell, EntryRuntime};
use crate::{Comparison, ComparisonInput, ComparisonRecipe, Error, Kind};
use std::sync::Arc;

#[cfg(feature = "file-comparison")]
pub(crate) use enabled::{Memo, Scratch};
#[cfg(not(feature = "file-comparison"))]
#[derive(Default)]
pub(crate) struct Scratch {}

#[allow(clippy::too_many_arguments)]
pub(crate) fn assess(
    recipe: ComparisonRecipe,
    shape: crate::Shape,
    runtime: &mut EntryRuntime,
    source: &AcquisitionCell,
    target: &AcquisitionCell,
    scratch: &Scratch,
    source_path: &std::path::Path,
    target_path: &std::path::Path,
    acquire: &impl Acquire,
) -> Result<Comparison, Arc<Error>> {
    let input = ComparisonInput {
        shape,
        facts: runtime.view(),
        source_path,
        target_path,
    };
    #[cfg(feature = "phase-diagnostics")]
    let cheap = if let Some(p) = acquire.phases() {
        crate::phase::dispatch_denominators(p, shape);
        recipe.cheap_with_phases(input, p)
    } else {
        recipe.cheap(input)
    };
    #[cfg(not(feature = "phase-diagnostics"))]
    let cheap = recipe.cheap(input);
    let cheap = cheap.map_err(|cause| match cause.downcast::<Error>() {
        Ok(e) => Arc::new(*e),
        Err(cause) => Arc::new(Error::Refused {
            path: target_path.to_owned(),
            source: cause,
        }),
    })?;
    if cheap != Comparison::Equal
        || shape.source_kind() != Some(Kind::File)
        || (recipe.layout().is_none() && recipe.content().is_none())
    {
        return Ok(cheap);
    }
    #[cfg(feature = "file-comparison")]
    let result = enabled::heavy(recipe, runtime, source, target, scratch, acquire);
    #[cfg(not(feature = "file-comparison"))]
    let result = {
        let _ = (source, target, scratch, acquire);
        Ok(Comparison::Unsupported {
            code: diff_dirs_tree_observe::file::BACKEND_UNAVAILABLE,
        })
    };
    if let Ok(compared) = &result {
        runtime.terminal_comparison = crate::RecipeTerminal::new(recipe, *compared).map(Arc::new);
    }
    result
}

#[cfg(feature = "file-comparison")]
mod enabled {
    use super::*;
    use crate::{
        ContentCheck, FileComparisonFacts, FullDigest, LayoutCheck, PairComparisonFacts,
        SampleDigest,
    };
    use diff_dirs_tree_observe::file::{
        ADDRESS_DOMAIN, OBSERVATION_LIMIT, OBSERVED_CHANGE, Observed, RegularFile,
    };
    use diff_dirs_tree_observe::layout::{
        LayoutBinding, LayoutCursor, LayoutEncoder, LayoutRun, MAX_DIRECT_RUNS,
    };
    use std::collections::{HashMap, VecDeque};
    use std::fs::Metadata;
    use std::sync::Mutex;
    use xxhash_rust::{xxh3::Xxh3, xxh64::Xxh64};

    const CHUNK: usize = 64 * 1024;
    const IDLE_ENTRIES: usize = 8;
    const IDLE_BYTES: usize = 1024 * 1024;
    macro_rules! work {
        ($a:expr,$name:ident,$n:expr) => {
            #[cfg(feature = "phase-diagnostics")]
            if let Some(p) = $a.phases() {
                p.work(diff_dirs_measure_phases::WorkCounter::$name, $n);
            }
        };
    }
    #[derive(Clone, Copy)]
    enum Stage {
        ContentSample,
        ContentFull,
        ContentExact,
        LayoutSample,
        LayoutFull,
        LayoutDirect,
    }
    fn stage(stage: Stage, acquire: &impl Acquire, f: impl FnOnce() -> Comparison) -> Comparison {
        #[cfg(feature = "phase-diagnostics")]
        if let Some(p) = acquire.phases() {
            use diff_dirs_measure_phases::{Class, Outcome};
            let class = match stage {
                Stage::ContentSample => Class::COMPARE_CONTENT_SAMPLE,
                Stage::ContentFull => Class::COMPARE_CONTENT_FULL,
                Stage::ContentExact => Class::COMPARE_CONTENT_EXACT,
                Stage::LayoutSample => Class::COMPARE_LAYOUT_SAMPLE,
                Stage::LayoutFull => Class::COMPARE_LAYOUT_FULL,
                Stage::LayoutDirect => Class::COMPARE_EXTENT_MAP,
            };
            return p
                .comparison(
                    class,
                    || Ok::<_, std::convert::Infallible>(f()),
                    |c| match c {
                        Comparison::Equal => Outcome::Equal,
                        Comparison::Different => Outcome::Different,
                        Comparison::Unsupported { .. } => Outcome::Unsupported,
                        Comparison::Unresolved { .. } => Outcome::Unresolved,
                        Comparison::NotAssessed => Outcome::NotAssessed,
                    },
                )
                .unwrap();
        }
        let _ = (stage, acquire);
        f()
    }
    type ResultOf<T> = Result<Observed<T>, Arc<Error>>;
    #[derive(Default)]
    pub(crate) struct Memo {
        open_failure: Option<Arc<Error>>,
        content_samples: HashMap<u64, ResultOf<SampleDigest>>,
        content_full: Option<ResultOf<FullDigest>>,
        layout_samples: HashMap<u64, ResultOf<SampleDigest>>,
        layout_full: Option<ResultOf<FullDigest>>,
        layout_direct: Option<ResultOf<()>>,
        binding: Option<ResultOf<LayoutBinding>>,
    }
    enum State {
        Content(Box<ContentState>),
        Layout(Box<LayoutState>),
        Map(RegularFile, Vec<LayoutRun>),
    }
    impl State {
        fn charge(&self) -> usize {
            std::mem::size_of::<Self>()
                + match self {
                    Self::Content(s) => {
                        std::mem::size_of::<ContentState>() + s.file.owned_capacity()
                    }
                    Self::Layout(s) => {
                        std::mem::size_of::<LayoutState>()
                            + s.cursor.owned_capacity()
                            + s.file.owned_capacity()
                    }
                    Self::Map(f, v) => {
                        f.owned_capacity() + v.capacity() * std::mem::size_of::<LayoutRun>()
                    }
                }
        }
    }
    type ScratchKey = (usize, u8, u64);
    type IdleStates = VecDeque<(ScratchKey, State)>;
    #[derive(Default)]
    pub(crate) struct Scratch {
        idle: Mutex<IdleStates>,
    }
    impl Scratch {
        fn take_kind(&self, cell: usize, kind: u8) -> Option<State> {
            let mut idle = self.idle.lock().expect("comparison scratch poisoned");
            let i = idle
                .iter()
                .position(|((c, k, _), _)| *c == cell && *k == kind)?;
            idle.remove(i).map(|(_, s)| s)
        }
        fn take(&self, key: (usize, u8, u64)) -> Option<State> {
            let mut idle = self.idle.lock().expect("comparison scratch poisoned");
            let i = idle.iter().position(|(k, _)| *k == key)?;
            idle.remove(i).map(|(_, s)| s)
        }
        fn put(&self, key: (usize, u8, u64), state: State, _acquire: &impl Acquire) {
            let charge = state.charge();
            if charge > IDLE_BYTES {
                return;
            }
            let mut idle = self.idle.lock().expect("comparison scratch poisoned");
            idle.retain(|(k, _)| *k != key);
            while idle.len() >= IDLE_ENTRIES
                || idle.iter().map(|(_, s)| s.charge()).sum::<usize>() + charge > IDLE_BYTES
            {
                idle.pop_front();
            }
            idle.push_back((key, state));
            work!(
                _acquire,
                IdleScratchBytesPeak,
                idle.iter().map(|(_, s)| s.charge()).sum::<usize>() as u64
            );
            work!(_acquire, IdleDescriptorsPeak, idle.len() as u64);
        }
    }
    fn comparison<T>(v: &Observed<T>) -> Option<Comparison> {
        match v {
            Observed::Ready(_) => None,
            Observed::Unsupported(code) => Some(Comparison::Unsupported { code: *code }),
            Observed::Unresolved(code) => Some(Comparison::Unresolved { code: *code }),
        }
    }
    macro_rules! ready {
        ($v:expr) => {
            match $v {
                Observed::Ready(v) => v,
                other => return Ok(other.map(|_| unreachable!())),
            }
        };
    }
    fn compare<T: PartialEq>(a: &Observed<T>, b: &Observed<T>) -> Comparison {
        comparison(a).or_else(|| comparison(b)).unwrap_or_else(|| {
            if a == b {
                Comparison::Equal
            } else {
                Comparison::Different
            }
        })
    }
    fn verify<T>(file: &RegularFile, value: T, acquire: &impl Acquire) -> ResultOf<T> {
        Ok(acquire
            .verify_regular(file)
            .map_err(Arc::new)?
            .map(|()| value))
    }
    fn open(
        cell: &AcquisitionCell,
        expected: &Metadata,
        acquire: &impl Acquire,
    ) -> ResultOf<RegularFile> {
        acquire
            .open_regular(cell.path(), expected)
            .map_err(Arc::new)
    }
    fn read(
        file: &RegularFile,
        offset: &mut u64,
        end: u64,
        mut feed: impl FnMut(&[u8]),
        acquire: &impl Acquire,
    ) -> ResultOf<()> {
        let mut buf = vec![0; CHUNK];
        while *offset < end {
            let n = (end - *offset).min(CHUNK as u64) as usize;
            let n = acquire
                .read_at(file, &mut buf[..n], *offset)
                .map_err(Arc::new)?;
            if n == 0 {
                return Ok(Observed::Unresolved(OBSERVED_CHANGE));
            }
            feed(&buf[..n]);
            *offset += n as u64;
        }
        verify(file, (), acquire)
    }
    /// st_size is a bound to verify, not an EOF certificate (notably on procfs).
    /// Never read an unbounded remainder to repair an inconsistent observation.
    fn eof(file: &RegularFile, acquire: &impl Acquire) -> ResultOf<()> {
        let mut byte = [0];
        if acquire
            .read_at(file, &mut byte, file.stamp().len)
            .map_err(Arc::new)?
            != 0
        {
            return Ok(Observed::Unresolved(OBSERVED_CHANGE));
        }
        verify(file, (), acquire)
    }
    struct ContentState {
        file: RegularFile,
        full: Xxh3,
        offset: u64,
    }
    impl ContentState {
        fn sample(
            file: RegularFile,
            end: u64,
            acquire: &impl Acquire,
        ) -> ResultOf<(SampleDigest, Self)> {
            let mut state = Self {
                file,
                full: Xxh3::with_seed(0),
                offset: 0,
            };
            let mut sample = Xxh64::new(0);
            ready!(read(
                &state.file,
                &mut state.offset,
                end,
                |b| {
                    sample.update(b);
                    state.full.update(b);
                },
                acquire
            )?);
            Ok(Observed::Ready((
                SampleDigest {
                    covered: end,
                    xxh64: sample.digest(),
                },
                state,
            )))
        }
        fn full(mut self, acquire: &impl Acquire) -> ResultOf<FullDigest> {
            let end = self.file.stamp().len;
            ready!(read(
                &self.file,
                &mut self.offset,
                end,
                |b| self.full.update(b),
                acquire
            )?);
            ready!(eof(&self.file, acquire)?);
            Ok(Observed::Ready(FullDigest {
                covered: end,
                xxh3_128: self.full.digest128(),
            }))
        }
    }
    struct LayoutState {
        file: RegularFile,
        cursor: LayoutCursor,
        encoder: LayoutEncoder,
        full: Xxh3,
    }
    impl LayoutState {
        fn new(file: RegularFile) -> Self {
            let mut full = Xxh3::with_seed(0);
            let encoder = LayoutEncoder::new(file.stamp().len, |b| full.update(b));
            Self {
                file,
                cursor: LayoutCursor::default(),
                encoder,
                full,
            }
        }
        fn advance(
            &mut self,
            end: u64,
            mut sample: Option<(&mut LayoutEncoder, &mut Xxh64)>,
            acquire: &impl Acquire,
        ) -> ResultOf<()> {
            while let Some(run) = ready!(self.cursor.next(end, |start, end| {
                acquire
                    .fiemap_page(&self.file, start, end)
                    .map_err(Arc::new)
            })?) {
                if !self.encoder.push(run, |b| self.full.update(b)) {
                    return Ok(Observed::Unresolved(OBSERVED_CHANGE));
                }
                if let Some((encoder, hash)) = sample.as_mut()
                    && !encoder.push(run, |b| hash.update(b))
                {
                    return Ok(Observed::Unresolved(OBSERVED_CHANGE));
                }
            }
            verify(&self.file, (), acquire)
        }
        fn sample(
            file: RegularFile,
            end: u64,
            acquire: &impl Acquire,
        ) -> ResultOf<(SampleDigest, Self)> {
            let mut state = Self::new(file);
            let mut hash = Xxh64::new(0);
            let mut encoder = LayoutEncoder::new(end, |b| hash.update(b));
            ready!(state.advance(end, Some((&mut encoder, &mut hash)), acquire)?);
            if !encoder.finish(|b| hash.update(b)) {
                return Ok(Observed::Unresolved(OBSERVED_CHANGE));
            }
            Ok(Observed::Ready((
                SampleDigest {
                    covered: end,
                    xxh64: hash.digest(),
                },
                state,
            )))
        }
        fn full(mut self, acquire: &impl Acquire) -> ResultOf<FullDigest> {
            let len = self.file.stamp().len;
            ready!(self.advance(len, None, acquire)?);
            if !self.encoder.finish(|b| self.full.update(b)) {
                return Ok(Observed::Unresolved(OBSERVED_CHANGE));
            }
            Ok(Observed::Ready(FullDigest {
                covered: len,
                xxh3_128: self.full.digest128(),
            }))
        }
    }

    fn exact(s: &RegularFile, t: &RegularFile, acquire: &impl Acquire) -> ResultOf<bool> {
        let mut sb = vec![0; CHUNK];
        let mut tb = vec![0; CHUNK];
        let mut at = 0;
        while at < s.stamp().len {
            let n = (s.stamp().len - at).min(CHUNK as u64) as usize;
            // Independent short reads must not make equal files look different.
            for (file, buf) in [(s, &mut sb), (t, &mut tb)] {
                let mut got = 0;
                while got < n {
                    let count = acquire
                        .read_at(file, &mut buf[got..n], at + got as u64)
                        .map_err(Arc::new)?;
                    if count == 0 {
                        return Ok(Observed::Unresolved(OBSERVED_CHANGE));
                    }
                    got += count;
                }
            }
            if sb[..n] != tb[..n] {
                ready!(verify(s, (), acquire)?);
                return verify(t, false, acquire);
            }
            at += n as u64;
        }
        ready!(eof(s, acquire)?);
        Ok(eof(t, acquire)?.map(|()| true))
    }
    fn map(file: &RegularFile, acquire: &impl Acquire) -> ResultOf<Vec<LayoutRun>> {
        let mut runs: Vec<LayoutRun> = Vec::new();
        let mut cursor = LayoutCursor::default();
        while let Some(run) = ready!(cursor.next(file.stamp().len, |a, b| {
            acquire.fiemap_page(file, a, b).map_err(Arc::new)
        })?) {
            if let Some(last) = runs.last_mut() {
                let adjacent = match (last.physical, run.physical) {
                    (None, None) => true,
                    (Some(a), Some(b)) => a.checked_add(last.length) == Some(b),
                    _ => false,
                };
                if adjacent {
                    last.length += run.length;
                    continue;
                }
            }
            if runs.len() == MAX_DIRECT_RUNS {
                return Ok(Observed::Unresolved(OBSERVATION_LIMIT));
            }
            runs.push(run);
        }
        verify(file, runs, acquire)
    }

    pub(super) fn heavy(
        recipe: ComparisonRecipe,
        runtime: &mut EntryRuntime,
        source: &AcquisitionCell,
        target: &AcquisitionCell,
        scratch: &Scratch,
        acquire: &impl Acquire,
    ) -> Result<Comparison, Arc<Error>> {
        let s = runtime
            .source
            .as_ref()
            .expect("compatible source")
            .attributes
            .as_ref()
            .expect("recipe attributes");
        let t = runtime
            .target
            .as_ref()
            .expect("compatible target")
            .attributes
            .as_ref()
            .expect("recipe attributes");
        // Cell-local serialization never holds the shared scratch-cache lock over I/O
        // and allocates `Memo` lazily only when a heavy comparison recipe actually runs.
        let comparison_memo = source.comparison_memo();
        let mut memo = comparison_memo.lock().expect("comparison memo poisoned");
        if let Some(e) = &memo.open_failure {
            return Err(e.clone());
        }
        let sf = match open(source, s, acquire) {
            Ok(v) => v,
            Err(e) => {
                memo.open_failure = Some(e.clone());
                return Err(e);
            }
        };
        if let Some(c) = comparison(&sf) {
            return Ok(c);
        }
        let Observed::Ready(sf) = sf else {
            unreachable!()
        };
        let tf = open(target, t, acquire)?;
        if let Some(c) = comparison(&tf) {
            return Ok(c);
        }
        let Observed::Ready(tf) = tf else {
            unreachable!()
        };
        let mut scompact = FileComparisonFacts::new(sf.stamp());
        let mut tcompact = FileComparisonFacts::new(tf.stamp());
        let mut pair = PairComparisonFacts::default();
        let key = source as *const AcquisitionCell as usize;
        let result = (|| {
            // Static conjunction: layout always precedes contents.
            if let Some(check) = recipe.layout() {
                if let Some(Err(e)) = &memo.binding {
                    return Err(e.clone());
                }
                let fresh_binding = match acquire.layout_binding(&sf).map_err(Arc::new) {
                    Ok(v) => v,
                    Err(e) => {
                        memo.binding = Some(Err(e.clone()));
                        return Err(e);
                    }
                };
                if let Some(old) = &memo.binding {
                    if old.clone()? != fresh_binding {
                        return Ok(Comparison::Unresolved {
                            code: OBSERVED_CHANGE,
                        });
                    }
                } else {
                    memo.binding = Some(Ok(fresh_binding.clone()));
                }
                let sb = fresh_binding;
                if let Some(c) = comparison(&sb) {
                    return Ok(c);
                }
                let tb = acquire.layout_binding(&tf).map_err(Arc::new)?;
                if let Some(c) = comparison(&sb).or_else(|| comparison(&tb)) {
                    return Ok(c);
                }
                let (Observed::Ready(sb), Observed::Ready(tb)) = (sb, tb) else {
                    unreachable!()
                };
                scompact.layout_domain = Some(sb.domain);
                tcompact.layout_domain = Some(tb.domain);
                scompact.layout_binding = Some(sb);
                tcompact.layout_binding = Some(tb);
                if sb.domain != tb.domain {
                    return Ok(Comparison::Unsupported {
                        code: ADDRESS_DOMAIN,
                    });
                }
                let c = layout(
                    check,
                    sf,
                    tf,
                    key,
                    &mut memo,
                    scratch,
                    &mut scompact,
                    &mut tcompact,
                    &mut pair,
                    acquire,
                )?;
                if c != Comparison::Equal || recipe.content().is_none() {
                    return Ok(c);
                }
                // Layout continuation owns/drops its descriptors. Contents use new
                // no-follow descriptors checked against the same admitted stamps.
                let sf = open(source, s, acquire)?;
                let tf = open(target, t, acquire)?;
                if let Some(c) = comparison(&sf).or_else(|| comparison(&tf)) {
                    return Ok(c);
                }
                let (Observed::Ready(sf), Observed::Ready(tf)) = (sf, tf) else {
                    unreachable!()
                };
                return content(
                    recipe.content().unwrap(),
                    sf,
                    tf,
                    key,
                    &mut memo,
                    scratch,
                    &mut scompact,
                    &mut tcompact,
                    &mut pair,
                    acquire,
                );
            }
            content(
                recipe.content().expect("heavy recipe"),
                sf,
                tf,
                key,
                &mut memo,
                scratch,
                &mut scompact,
                &mut tcompact,
                &mut pair,
                acquire,
            )
        })();
        if result.is_ok() {
            for (cell, expected) in [(source, s), (target, t)] {
                let metadata = match acquire.path_metadata(cell.path()) {
                    Ok(m) => m,
                    Err(Error::Io { source, .. })
                        if source.kind() == std::io::ErrorKind::NotFound =>
                    {
                        return Ok(Comparison::Unresolved {
                            code: OBSERVED_CHANGE,
                        });
                    }
                    Err(e) => return Err(Arc::new(e)),
                };
                if !metadata.is_file()
                    || crate::ObjectStamp::from_metadata(&metadata)
                        != crate::ObjectStamp::from_metadata(expected)
                {
                    return Ok(Comparison::Unresolved {
                        code: OBSERVED_CHANGE,
                    });
                }
            }
        }
        runtime.source.as_mut().unwrap().comparison = Some(Arc::new(scompact));
        runtime.target.as_mut().unwrap().comparison = Some(Arc::new(tcompact));
        runtime.paired_comparison = Some(Arc::new(pair));
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn content(
        check: ContentCheck,
        sf: RegularFile,
        tf: RegularFile,
        key: usize,
        memo: &mut Memo,
        scratch: &Scratch,
        s: &mut FileComparisonFacts,
        t: &mut FileComparisonFacts,
        pair: &mut PairComparisonFacts,
        acquire: &impl Acquire,
    ) -> Result<Comparison, Arc<Error>> {
        if check == ContentCheck::ExactBytes {
            work!(acquire, ExactSourcePasses, 1);
            let v = exact(&sf, &tf, acquire)?;
            let c = stage(Stage::ContentExact, acquire, || {
                comparison(&v).unwrap_or_else(|| {
                    if v == Observed::Ready(true) {
                        Comparison::Equal
                    } else {
                        Comparison::Different
                    }
                })
            });
            pair.content_exact = Some(v);
            return Ok(c);
        }
        let len = sf.stamp().len;
        let mut sf = Some(sf);
        let mut source_state = None;
        let target_state;
        if let ContentCheck::SampledHash(n) = check {
            let end = len.min(n.get());
            let skey = (key, 0, n.get());
            let sample = if let Some(sample) = memo.content_samples.get(&n.get()) {
                work!(acquire, ContentSampleHits, 1);
                sample.clone()
            } else {
                let result = ContentState::sample(sf.take().unwrap(), end, acquire);
                let sample = result.map(|v| {
                    v.map(|(digest, state)| {
                        source_state = Some(state);
                        digest
                    })
                });
                memo.content_samples.insert(n.get(), sample.clone());
                sample
            }?;
            s.content_sample = Some(sample.clone());
            if let Some(c) = comparison(&sample) {
                return Ok(c);
            }
            if source_state.is_none()
                && let Some(State::Content(state)) = scratch.take(skey)
            {
                if let Some(c) = comparison(&verify(&state.file, (), acquire)?) {
                    return Ok(c);
                }
                source_state = Some(*state);
            }
            let target_sample = ContentState::sample(tf, end, acquire)?;
            let mut ts = None;
            let target_sample = target_sample.map(|(digest, state)| {
                ts = Some(state);
                digest
            });
            s.content_sample = Some(sample.clone());
            t.content_sample = Some(target_sample.clone());
            let c = stage(Stage::ContentSample, acquire, || {
                compare(&sample, &target_sample)
            });
            if c != Comparison::Equal {
                if c == Comparison::Different {
                    work!(acquire, ContentSampleRejects, 1);
                }
                if let Some(state) = source_state {
                    scratch.put(skey, State::Content(Box::new(state)), acquire);
                }
                return Ok(c);
            }
            target_state = ts.expect("ready target sample");
            if memo.content_full.is_none() && source_state.is_none() {
                // The bounded continuation was evicted. The short digest cannot
                // seed XXH3: explicitly reread the prefix into a new full state.
                work!(acquire, ContentPrefixRereads, 1);
                source_state = Some(ContentState {
                    file: sf.take().unwrap(),
                    full: Xxh3::with_seed(0),
                    offset: 0,
                });
            }
        } else {
            target_state = ContentState {
                file: tf,
                full: Xxh3::with_seed(0),
                offset: 0,
            };
            source_state = if memo.content_full.is_none() {
                match scratch.take_kind(key, 0) {
                    Some(State::Content(state)) => {
                        if let Some(c) = comparison(&verify(&state.file, (), acquire)?) {
                            return Ok(c);
                        }
                        Some(*state)
                    }
                    _ => None,
                }
            } else {
                None
            };
            if source_state.is_none()
                && memo.content_full.is_none()
                && !memo.content_samples.is_empty()
            {
                work!(acquire, ContentPrefixRereads, 1);
            }
            if source_state.is_none() {
                source_state = Some(ContentState {
                    file: sf.take().unwrap(),
                    full: Xxh3::with_seed(0),
                    offset: 0,
                });
            }
        }
        work!(acquire, ContentFullReached, 1);
        let full = if let Some(full) = &memo.content_full {
            work!(acquire, ContentFullHits, 1);
            match full.clone()? {
                Observed::Ready(digest) => {
                    let file = source_state
                        .as_ref()
                        .map(|state| &state.file)
                        .or(sf.as_ref())
                        .expect("fresh source or continuation");
                    eof(file, acquire).map(|v| v.map(|()| digest))
                }
                other => Ok(other),
            }
        } else {
            let full = source_state
                .expect("source continuation or reread")
                .full(acquire);
            memo.content_full = Some(full.clone());
            full
        }?;
        s.content_full = Some(full.clone());
        if let Some(c) = comparison(&full) {
            return Ok(c);
        }
        let target_full = target_state.full(acquire)?;
        s.content_full = Some(full.clone());
        t.content_full = Some(target_full.clone());
        Ok(stage(Stage::ContentFull, acquire, || {
            compare(&full, &target_full)
        }))
    }

    #[allow(clippy::too_many_arguments)]
    fn layout(
        check: LayoutCheck,
        sf: RegularFile,
        tf: RegularFile,
        key: usize,
        memo: &mut Memo,
        scratch: &Scratch,
        s: &mut FileComparisonFacts,
        t: &mut FileComparisonFacts,
        pair: &mut PairComparisonFacts,
        acquire: &impl Acquire,
    ) -> Result<Comparison, Arc<Error>> {
        if check == LayoutCheck::Direct {
            if let Some(outcome) = &memo.layout_direct {
                let outcome = outcome.clone()?;
                if let Some(c) = comparison(&outcome) {
                    pair.layout_direct = Some(outcome.map(|()| unreachable!()));
                    return Ok(c);
                }
            }
            let (sf, runs) = match scratch.take((key, 2, 0)) {
                Some(State::Map(f, runs)) => {
                    work!(acquire, LayoutMapHits, 1);
                    if let Some(c) = comparison(&verify(&f, (), acquire)?) {
                        return Ok(c);
                    }
                    (f, Observed::Ready(runs))
                }
                _ => {
                    if matches!(memo.layout_direct, Some(Ok(Observed::Ready(())))) {
                        work!(acquire, LayoutMapRereads, 1);
                    }
                    let result = map(&sf, acquire);
                    memo.layout_direct = Some(
                        result
                            .as_ref()
                            .map(|v| v.as_ref().map(|_| ()))
                            .map_err(Arc::clone),
                    );
                    let runs = result?;
                    (sf, runs)
                }
            };
            if let Some(c) = comparison(&runs) {
                pair.layout_direct = Some(runs.map(|_| unreachable!()));
                return Ok(c);
            }
            let target = map(&tf, acquire)?;
            let c = stage(Stage::LayoutDirect, acquire, || compare(&runs, &target));
            pair.layout_direct = Some(match (&runs, &target) {
                (Observed::Ready(a), Observed::Ready(b)) => Observed::Ready(a == b),
                _ => match c {
                    Comparison::Unsupported { code } => Observed::Unsupported(code),
                    Comparison::Unresolved { code } => Observed::Unresolved(code),
                    _ => unreachable!(),
                },
            });
            if let Observed::Ready(runs) = runs {
                scratch.put((key, 2, 0), State::Map(sf, runs), acquire);
            }
            return Ok(c);
        }
        let len = sf.stamp().len;
        let mut sf = Some(sf);
        let mut source_state = None;
        let target_state;
        if let LayoutCheck::SampledHash(n) = check {
            let end = len.min(n.get());
            let skey = (key, 1, n.get());
            let sample = if let Some(sample) = memo.layout_samples.get(&n.get()) {
                work!(acquire, LayoutSampleHits, 1);
                sample.clone()
            } else {
                let result = LayoutState::sample(sf.take().unwrap(), end, acquire);
                let sample = result.map(|v| {
                    v.map(|(digest, state)| {
                        source_state = Some(state);
                        digest
                    })
                });
                memo.layout_samples.insert(n.get(), sample.clone());
                sample
            }?;
            s.layout_sample = Some(sample.clone());
            if let Some(c) = comparison(&sample) {
                return Ok(c);
            }
            if source_state.is_none()
                && let Some(State::Layout(state)) = scratch.take(skey)
            {
                if let Some(c) = comparison(&verify(&state.file, (), acquire)?) {
                    return Ok(c);
                }
                source_state = Some(*state);
            }
            let mut ts = None;
            let target_sample = LayoutState::sample(tf, end, acquire)?.map(|(digest, state)| {
                ts = Some(state);
                digest
            });
            s.layout_sample = Some(sample.clone());
            t.layout_sample = Some(target_sample.clone());
            let c = stage(Stage::LayoutSample, acquire, || {
                compare(&sample, &target_sample)
            });
            if c != Comparison::Equal {
                if c == Comparison::Different {
                    work!(acquire, LayoutSampleRejects, 1);
                }
                if let Some(state) = source_state {
                    scratch.put(skey, State::Layout(Box::new(state)), acquire);
                }
                return Ok(c);
            }
            target_state = ts.expect("ready target sample");
            if memo.layout_full.is_none() && source_state.is_none() {
                work!(acquire, LayoutPrefixRereads, 1);
                source_state = Some(LayoutState::new(sf.take().unwrap()));
            }
        } else {
            source_state = if memo.layout_full.is_none() {
                match scratch.take_kind(key, 1) {
                    Some(State::Layout(state)) => {
                        if let Some(c) = comparison(&verify(&state.file, (), acquire)?) {
                            return Ok(c);
                        }
                        Some(*state)
                    }
                    _ => None,
                }
            } else {
                None
            };
            if source_state.is_none()
                && memo.layout_full.is_none()
                && !memo.layout_samples.is_empty()
            {
                work!(acquire, LayoutPrefixRereads, 1);
            }
            if source_state.is_none() {
                source_state = Some(LayoutState::new(sf.take().unwrap()));
            }
            target_state = LayoutState::new(tf);
        }
        work!(acquire, LayoutFullReached, 1);
        let full = if let Some(full) = &memo.layout_full {
            work!(acquire, LayoutFullHits, 1);
            full.clone()
        } else {
            let full = source_state
                .expect("source continuation or reread")
                .full(acquire);
            memo.layout_full = Some(full.clone());
            full
        }?;
        s.layout_full = Some(full.clone());
        if let Some(c) = comparison(&full) {
            return Ok(c);
        }
        let target_full = target_state.full(acquire)?;
        s.layout_full = Some(full.clone());
        t.layout_full = Some(target_full.clone());
        Ok(stage(Stage::LayoutFull, acquire, || {
            compare(&full, &target_full)
        }))
    }
}
