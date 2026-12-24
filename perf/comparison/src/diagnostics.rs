use crate::Result;
use diff_dirs_tree_inspect::SourceSession;
use serde_json::Value;
#[cfg(feature = "phase-diagnostics")]
use serde_json::json;
use std::path::Path;

/// One run total: source work is not duplicated into each destination's counters.
pub struct Recorder {
    #[cfg(feature = "phase-diagnostics")]
    inner: diff_dirs_measure_phases::RunRecorder,
}
impl Recorder {
    pub fn new(threads: usize) -> Result<Self> {
        #[cfg(feature = "phase-diagnostics")]
        {
            Ok(Self {
                inner: diff_dirs_measure_phases::RunRecorder::new(
                    diff_dirs_measure_phases::RecorderConfig {
                        worker_shards: threads,
                        histograms: cfg!(feature = "phase-histograms"),
                        coverage: "comparison-primitives-v1",
                        ..Default::default()
                    },
                )?,
            })
        }
        #[cfg(not(feature = "phase-diagnostics"))]
        {
            let _ = threads;
            Ok(Self {})
        }
    }
    pub fn session(&self, root: &Path) -> SourceSession {
        #[cfg(feature = "phase-diagnostics")]
        {
            SourceSession::with_phases(root, self.inner.context())
        }
        #[cfg(not(feature = "phase-diagnostics"))]
        {
            SourceSession::new(root)
        }
    }
    pub fn snapshot(&self) -> Result<Value> {
        #[cfg(not(feature = "phase-diagnostics"))]
        {
            Ok(Value::Null)
        }
        #[cfg(feature = "phase-diagnostics")]
        {
            use diff_dirs_measure_phases::{CLASS_TABLE, Class, WORK_COUNTERS, WorkCounter};
            let s = self.inner.snapshot();
            if !s.validity.valid {
                return Err("invalid phase recorder snapshot".into());
            }
            let classes = s
                .classes
                .iter()
                .map(|c| {
                    (
                        c.name.to_string(),
                        json!({"count":c.count,"duration_ns":c.duration_ns,
                "status":format!("{:?}",c.status),"outcomes":Class::by_name(c.name).unwrap().domain().outcomes().iter().map(|o|
                    (o.name().to_string(),json!(c.outcomes[o.index()]))).collect::<serde_json::Map<_,_>>(),
                "histogram":c.histogram.as_ref().map(|h|h.to_vec())}),
                    )
                })
                .collect::<serde_json::Map<_, _>>();
            let work = WORK_COUNTERS
                .iter()
                .zip(s.work)
                .map(|(name, value)| (name.to_string(), json!(value)))
                .collect::<serde_json::Map<_, _>>();
            Ok(
                json!({"class_table":CLASS_TABLE,"coverage":s.coverage,"valid":s.validity.valid,
                "duration_scope":"summed-elapsed-library-primitive-ns-not-exclusive-not-all-hash-cpu",
                "classes":classes,"work":work,"allocated_bytes":s.allocated_bytes,"events_recorded":s.events_recorded,
                "peak_fields":[WORK_COUNTERS[WorkCounter::IdleScratchBytesPeak as usize],WORK_COUNTERS[WorkCounter::IdleDescriptorsPeak as usize]],
                "unavailable":{"source_target_byte_split":null,"prefix_continuation_byte_split":null,"hash_ingested_bytes":null,
                    "raw_extents":null,"normalized_ranges":null,"total_live_comparison_fd_peak":null,"total_live_scratch_peak":null,"closes":null},
                "bounds":{"idle_entries":8,"idle_payload_bytes":1048576,"read_chunk_bytes":65536,"exact_paired_buffers":2,
                    "fiemap_page_extents":256,"fiemap_pages_per_cursor":4096,"direct_runs_per_side":4096,
                    "comparison_fds":"eight idle plus conservative three per active leaf worker; listings separate"}}),
            )
        }
    }
}

pub fn validate(value: &Value, heavy_content: bool, heavy_layout: bool) -> Result<()> {
    if value.is_null() {
        return Err("diagnostic counters unavailable, not zero".into());
    }
    if value["class_table"] != "diff-dirs.phases-v2"
        || value["coverage"] != "comparison-primitives-v1"
        || value["valid"] != true
    {
        return Err("invalid comparison diagnostic identity".into());
    }
    let classes = value["classes"].as_object().ok_or("missing class table")?;
    if classes.len() != diff_dirs_measure_phases::Class::all().len() {
        return Err("incomplete class table".into());
    }
    for class in diff_dirs_measure_phases::Class::all() {
        let c = classes.get(class.name).ok_or("missing production class")?;
        if c["status"] != format!("{:?}", class.status) {
            return Err("incorrect class capability status".into());
        }
        let count = c["count"].as_u64().ok_or("missing class count")?;
        let duration = c["duration_ns"].as_u64().ok_or("missing class duration")?;
        let mut sum = 0u64;
        for n in c["outcomes"]
            .as_object()
            .ok_or("missing class outcomes")?
            .values()
        {
            sum = sum
                .checked_add(n.as_u64().ok_or("invalid outcome count")?)
                .ok_or("counter overflow")?;
        }
        if sum != count || count == 0 && duration != 0 {
            return Err("invalid class outcome arithmetic".into());
        }
        if class.name.starts_with("effect.") && count != 0 {
            return Err("read-only comparison recorded effects".into());
        }
        let domain = class.domain.outcomes();
        if c["outcomes"].as_object().unwrap().len() != domain.len()
            || domain.iter().any(|o| {
                c["outcomes"]
                    .get(o.name())
                    .and_then(Value::as_u64)
                    .is_none()
            })
        {
            return Err("incorrect phase outcome domain".into());
        }
        if let Some(h) = c["histogram"].as_array()
            && h.iter()
                .map(|v| v.as_u64().unwrap_or(u64::MAX))
                .try_fold(0u64, u64::checked_add)
                != Some(count)
        {
            return Err("invalid histogram arithmetic".into());
        }
    }
    let work = value["work"].as_object().ok_or("missing work counters")?;
    if work.len() != diff_dirs_measure_phases::WORK_COUNTERS.len() {
        return Err("incomplete actual work counter table".into());
    }
    for name in diff_dirs_measure_phases::WORK_COUNTERS {
        if work.get(*name).and_then(Value::as_u64).is_none() {
            return Err("missing actual work quantity".into());
        }
    }
    if !heavy_content && (work["content.bytes"] != 0 || work["content.reads"] != 0)
        || !heavy_layout && (work["layout.pages"] != 0 || work["layout.syncs"] != 0)
    {
        return Err("unselected content/layout acquisition".into());
    }
    if work["scratch.idle_bytes_peak"].as_u64().unwrap() > 1048576
        || work["scratch.idle_descriptors_peak"].as_u64().unwrap() > 8
    {
        return Err("idle scratch bound exceeded".into());
    }
    Ok(())
}
