use super::*;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Difference {
    Length,
    HoleVersusMapped,
    Address,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "result", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Relation {
    Equal,
    PrefixMatch {
        coverage_end: u64,
        full_follow_up_required: bool,
    },
    Different {
        offset: u64,
        difference: Difference,
    },
    Unsupported {
        issue: Issue,
    },
    Unresolved {
        issue: Issue,
    },
}
impl Relation {
    pub(crate) fn issue(issue: Issue) -> Self {
        match issue.category {
            Category::Unsupported => Self::Unsupported { issue },
            Category::Unresolved => Self::Unresolved { issue },
        }
    }
}

/// Validate geometry/progress independently of any production normalizer. A
/// straddling first/last extent is valid; its coverage is clipped by the caller.
pub(crate) fn page_coverage(page: &RawPage, start: u64, end: u64) -> Result<(u64, bool), Issue> {
    let bad = |reason, detail| Issue::unresolved(reason, start, detail);
    if page.start != start
        || page.length != end.saturating_sub(start)
        || start >= end
        || page.input_flags != SYNC
        || page.output_flags != SYNC
        || page.capacity == 0
        || page.capacity > 256
        || page.reported_extents != page.extents.len() as u32
        || page.reported_extents > page.capacity
    {
        return Err(bad(
            Reason::MalformedPage,
            "FIEMAP query/response fields or bounded count disagree",
        ));
    }
    let mut previous_end = start;
    for (i, e) in page.extents.iter().enumerate() {
        let next = e
            .end()
            .filter(|next| *next > e.logical)
            .ok_or_else(|| bad(Reason::InvalidExtent, "zero/overflowed logical extent"))?;
        if next <= start {
            return Err(bad(Reason::NoProgress, "extent makes no forward progress"));
        }
        if e.logical >= end
            || e.logical.max(start) < previous_end
            || (e.flags & LAST != 0 && i + 1 != page.extents.len())
        {
            return Err(bad(
                Reason::InvalidExtent,
                "unordered/overlapping/out-of-query extent or nonterminal LAST",
            ));
        }
        previous_end = next;
    }
    let complete = page
        .extents
        .last()
        .is_none_or(|e| e.flags & LAST != 0 || previous_end >= end);
    Ok((if complete { end } else { previous_end }, complete))
}

#[derive(Clone)]
enum Mapping {
    Hole,
    Linear(u64),
    Invalid(Issue),
}
struct Span {
    start: u64,
    end: u64,
    mapping: Mapping,
}
struct Proof {
    spans: Vec<Span>,
    end: u64,
    stop: Option<Issue>,
}

fn mapped(e: &RawExtent, start: u64, sector: u32) -> Mapping {
    let issue = |category, reason, detail: &str| {
        Mapping::Invalid(Issue {
            category,
            reason,
            offset: start,
            flags: Some(e.flags),
            detail: detail.into(),
        })
    };
    if e.flags & (UNKNOWN | DELALLOC) != 0 {
        return issue(
            Category::Unresolved,
            Reason::PendingAllocation,
            "UNKNOWN/DELALLOC is unresolved, not a usable address",
        );
    }
    if e.flags & !(LAST | SHARED) != 0 {
        return issue(
            Category::Unsupported,
            Reason::UnsupportedFlags,
            "only incidental LAST and SHARED flags are supported; no nonlinear representation inference",
        );
    }
    if sector == 0
        || !sector.is_power_of_two()
        || !e.logical.is_multiple_of(u64::from(sector))
        || !e.physical.is_multiple_of(u64::from(sector))
        || !e.length.is_multiple_of(u64::from(sector))
    {
        return issue(
            Category::Unsupported,
            Reason::UnalignedExtent,
            "linear extent is not aligned to the observed Btrfs sector size",
        );
    }
    if e.physical.checked_add(e.length).is_none() {
        return issue(
            Category::Unresolved,
            Reason::AddressOverflow,
            "linear physical range overflows u64",
        );
    }
    match e.physical.checked_add(start - e.logical) {
        Some(physical) => Mapping::Linear(physical),
        None => issue(
            Category::Unresolved,
            Reason::AddressOverflow,
            "clipped address overflows u64",
        ),
    }
}

fn proof(observation: &Observation, eof: u64, sector: u32) -> Result<Proof, Issue> {
    if observation.limits.validate().is_err()
        || observation.pages.len() > observation.limits.max_pages as usize
        || observation.raw_extents() > observation.limits.max_extents as usize
    {
        return Err(Issue::unresolved(
            Reason::MalformedPage,
            0,
            "raw evidence exceeds its declared bounded observation limits",
        ));
    }
    let end = observation.scope.end(eof);
    let mut cursor = 0;
    let mut spans = Vec::new();
    let mut stop = observation.terminal.clone();
    let mut complete = end == 0;
    for page in &observation.pages {
        if complete {
            return Err(Issue::unresolved(
                Reason::MalformedPage,
                cursor,
                "pages after complete requested coverage",
            ));
        }
        let (next, done) = match page_coverage(page, cursor, end) {
            Ok(value) => value,
            Err(issue) => {
                stop = Some(issue);
                break;
            }
        };
        let mut at = cursor;
        for e in &page.extents {
            let lo = e.logical.max(cursor);
            let hi = e.end().unwrap().min(end);
            if lo > at {
                spans.push(Span {
                    start: at,
                    end: lo,
                    mapping: Mapping::Hole,
                });
            }
            spans.push(Span {
                start: lo,
                end: hi,
                mapping: mapped(e, lo, sector),
            });
            at = hi;
        }
        if done && at < end {
            spans.push(Span {
                start: at,
                end,
                mapping: Mapping::Hole,
            });
        }
        cursor = next;
        complete = done;
    }
    if observation.coverage_end != cursor {
        return Err(Issue::unresolved(
            Reason::MalformedPage,
            0,
            "declared coverage disagrees with checked raw pages",
        ));
    }
    if cursor < end && stop.is_none() {
        stop = Some(Issue::unresolved(
            Reason::IncompleteCoverage,
            cursor,
            "raw pages do not prove the remainder, including holes",
        ));
    }
    Ok(Proof {
        spans,
        end: cursor,
        stop,
    })
}

/// Collision-free reference interval sweep. Aligns logical boundaries, compares
/// holes/address functions and EOF, and ignores incidental segmentation/SHARED.
/// A mapping difference never means the corresponding logical bytes differ.
pub fn relation(a: &Observation, b: &Observation, scope: Scope) -> Relation {
    let invalid = |reason, detail| Relation::issue(Issue::unresolved(reason, 0, detail));
    if a.schema != OBSERVATION_SCHEMA
        || b.schema != OBSERVATION_SCHEMA
        || a.profile != PROFILE
        || b.profile != PROFILE
    {
        return Relation::issue(Issue::unsupported(
            Reason::ProfileMismatch,
            "unknown observation schema/profile",
        ));
    }
    for o in [a, b] {
        if o.before.is_none() || o.after != o.before {
            return Relation::issue(o.terminal.clone().unwrap_or_else(|| {
                Issue::unresolved(
                    Reason::MissingBinding,
                    0,
                    "no verified stable descriptor/name binding",
                )
            }));
        }
        if let Some(issue) = &o.terminal
            && (issue.reason.invalidates_binding() || issue.offset == 0 && o.pages.is_empty())
        {
            return Relation::issue(issue.clone());
        }
    }
    let a_binding = a.before.as_ref().unwrap();
    let b_binding = b.before.as_ref().unwrap();
    for (observation, binding) in [(a, a_binding), (b, b_binding)] {
        if observation.filesystem_type != Some(0x9123683e) {
            return Relation::issue(Issue::unsupported(
                Reason::Filesystem,
                "stable binding does not carry a Btrfs fstatfs observation",
            ));
        }
        let domain = &binding.domain;
        if domain.boot_id.is_empty()
            || domain.unique_mount_id == 0
            || domain.filesystem_id == [0; 16]
            || domain.sector_size < 512
            || domain.sector_size > 65536
            || !domain.sector_size.is_power_of_two()
            || binding.subvolume_id == 0
            || binding.inode == 0
        {
            return invalid(
                Reason::MissingBinding,
                "incomplete filesystem/mount/subvolume/inode binding",
            );
        }
    }
    if a_binding.domain != b_binding.domain {
        return Relation::issue(Issue::unsupported(
            Reason::DomainMismatch,
            "different boot/unique live mount/filesystem/sector domain; bare addresses are incomparable",
        ));
    }
    if a.size != Some(a_binding.size) || b.size != Some(b_binding.size) {
        return invalid(
            Reason::MissingBinding,
            "EOF differs from descriptor binding",
        );
    }
    if a_binding.size != b_binding.size {
        return Relation::Different {
            offset: a_binding.size.min(b_binding.size),
            difference: Difference::Length,
        };
    }
    let eof = a_binding.size;
    let end = scope.end(eof);
    let a_proof = match proof(a, eof, a_binding.domain.sector_size) {
        Ok(p) => p,
        Err(e) => return Relation::issue(e),
    };
    let b_proof = match proof(b, eof, b_binding.domain.sector_size) {
        Ok(p) => p,
        Err(e) => return Relation::issue(e),
    };
    let known_end = end.min(a_proof.end).min(b_proof.end);
    let (mut i, mut j, mut at) = (0, 0, 0);
    while at < known_end {
        let Some(sa) = a_proof.spans.get(i) else {
            return invalid(Reason::IncompleteCoverage, "missing source interval");
        };
        let Some(sb) = b_proof.spans.get(j) else {
            return invalid(Reason::IncompleteCoverage, "missing counterpart interval");
        };
        let next = known_end.min(sa.end).min(sb.end);
        if at < sa.start || at < sb.start || next <= at {
            return invalid(
                Reason::InvalidExtent,
                "interval sweep has a gap or no progress",
            );
        }
        let difference = match (&sa.mapping, &sb.mapping) {
            (Mapping::Invalid(issue), _) | (_, Mapping::Invalid(issue)) => {
                return Relation::issue(issue.clone());
            }
            (Mapping::Hole, Mapping::Hole) => None,
            (Mapping::Linear(pa), Mapping::Linear(pb)) => {
                if pa.checked_add(at - sa.start) != pb.checked_add(at - sb.start) {
                    Some(Difference::Address)
                } else {
                    None
                }
            }
            _ => Some(Difference::HoleVersusMapped),
        };
        if let Some(difference) = difference {
            return Relation::Different {
                offset: at,
                difference,
            };
        }
        at = next;
        if at == sa.end {
            i += 1;
        }
        if at == sb.end {
            j += 1;
        }
    }
    if known_end < end {
        let problem = if a_proof.end <= b_proof.end {
            a_proof.stop
        } else {
            b_proof.stop
        };
        return Relation::issue(problem.unwrap_or_else(|| {
            Issue::unresolved(
                Reason::IncompleteCoverage,
                known_end,
                "matching observed prefix requires complete follow-up",
            )
        }));
    }
    if end < eof {
        Relation::PrefixMatch {
            coverage_end: end,
            full_follow_up_required: true,
        }
    } else {
        Relation::Equal
    }
}
