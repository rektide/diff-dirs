//! Btrfs linear-layout observations and pure, bounded normalization vocabulary.
#[cfg(all(target_os = "linux", feature = "file-comparison"))]
use crate::file::ADDRESS_DOMAIN;
use crate::{
    Error,
    file::{
        BACKEND_UNAVAILABLE, OBSERVATION_LIMIT, Observed, RegularFile, UNRESOLVED_MAPPING,
        UNSUPPORTED_MAPPING,
    },
};

pub const PAGE_EXTENTS: usize = 256;
pub const MAX_PAGES: usize = 4096;
pub const MAX_DIRECT_RUNS: usize = 4096;

/// One live mount's Btrfs address space. Subvolume and anonymous st_dev are NOT
/// address-domain fields. Equal filesystem UUIDs alone are insufficient.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutDomain {
    pub unique_mount: u64,
    pub filesystem: [u8; 16],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutBinding {
    pub domain: LayoutDomain,
    pub subvolume: u64,
    pub inode: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CachedBtrfsDevice {
    pub(crate) filesystem: [u8; 16],
    pub(crate) subvolume: u64,
}

/// Per-walk cache of device-scoped (`st_dev`) Btrfs filesystem and subvolume identity
/// (`fstatfs`, `BTRFS_IOC_FS_INFO`, `BTRFS_IOC_GET_SUBVOL_INFO`).
///
/// On Linux Btrfs, every subvolume has its own synthetic anonymous `st_dev`, so `st_dev`
/// uniquely determines `(is_btrfs, fsid, subvolume)` within a walk while per-FD
/// `statx(AT_EMPTY_PATH, STATX_MNT_ID_UNIQUE)` is still queried on each handle so
/// bind-mount [`LayoutDomain`] semantics remain exact.
///
/// Backed by a small `Vec` (zero heap allocations when empty; linear scan across the
/// 1-2 `st_dev`s touched by an ordinary walk) and strictly scoped to a caller or walk
/// (never process-global).
#[derive(Clone, Debug, Default)]
pub struct LayoutBindingCache {
    entries: Vec<(u64, Observed<CachedBtrfsDevice>)>,
    hits: u64,
    misses: u64,
}

impl LayoutBindingCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of distinct `st_dev` entries cached.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Number of device-scoped cache hits served without `fstatfs`/Btrfs ioctls.
    pub fn hits(&self) -> u64 {
        self.hits
    }

    /// Number of device-scoped cache misses that probed `fstatfs`/Btrfs ioctls.
    pub fn misses(&self) -> u64 {
        self.misses
    }

    /// Drop all cached device entries and reset hit/miss counters.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.hits = 0;
        self.misses = 0;
    }

    #[cfg_attr(
        not(any(test, all(target_os = "linux", feature = "file-comparison"))),
        allow(dead_code)
    )]
    pub(crate) fn lookup_device(&mut self, dev: u64) -> Option<Observed<CachedBtrfsDevice>> {
        if let Some((_, obs)) = self.entries.iter().find(|(d, _)| *d == dev) {
            self.hits += 1;
            Some(obs.clone())
        } else {
            None
        }
    }

    #[cfg_attr(
        not(any(test, all(target_os = "linux", feature = "file-comparison"))),
        allow(dead_code)
    )]
    pub(crate) fn record_device(&mut self, dev: u64, obs: Observed<CachedBtrfsDevice>) {
        self.misses += 1;
        if let Some((_, slot)) = self.entries.iter_mut().find(|(d, _)| *d == dev) {
            *slot = obs;
        } else {
            self.entries.push((dev, obs));
        }
    }
}
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct RawExtent {
    pub logical: u64,
    pub physical: u64,
    pub length: u64,
    reserved64: [u64; 2],
    pub flags: u32,
    reserved: [u32; 3],
}
impl RawExtent {
    pub fn new(logical: u64, physical: u64, length: u64, flags: u32) -> Self {
        Self {
            logical,
            physical,
            length,
            flags,
            ..Self::default()
        }
    }
}
#[derive(Debug)]
pub struct LayoutPage {
    pub extents: Vec<RawExtent>,
}
/// A clipped logical run; None is an explicit hole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutRun {
    pub logical: u64,
    pub length: u64,
    pub physical: Option<u64>,
}

impl RegularFile {
    pub fn layout_binding(&self) -> Result<Observed<LayoutBinding>, Error> {
        #[cfg(all(target_os = "linux", feature = "file-comparison"))]
        {
            linux::binding(self)
        }
        #[cfg(not(all(target_os = "linux", feature = "file-comparison")))]
        {
            Ok(Observed::Unsupported(BACKEND_UNAVAILABLE))
        }
    }

    /// Observe Btrfs [`LayoutBinding`] while caching device-scoped (`st_dev`) filesystem
    /// and subvolume identity in `cache` and still probing per-FD `STATX_MNT_ID_UNIQUE`.
    pub fn layout_binding_cached(
        &self,
        cache: &mut LayoutBindingCache,
    ) -> Result<Observed<LayoutBinding>, Error> {
        #[cfg(all(target_os = "linux", feature = "file-comparison"))]
        {
            linux::binding_cached(self, cache)
        }
        #[cfg(not(all(target_os = "linux", feature = "file-comparison")))]
        {
            let _ = cache;
            Ok(Observed::Unsupported(BACKEND_UNAVAILABLE))
        }
    }

    /// Observe Btrfs [`LayoutBinding`] using the per-walk device cache owned by `resources`
    /// without holding any lock across syscalls.
    pub fn layout_binding_with_resources(
        &self,
        resources: &crate::ObservationResources,
    ) -> Result<Observed<LayoutBinding>, Error> {
        #[cfg(all(target_os = "linux", feature = "file-comparison"))]
        {
            linux::binding_with_resources(self, resources)
        }
        #[cfg(not(all(target_os = "linux", feature = "file-comparison")))]
        {
            let _ = resources;
            Ok(Observed::Unsupported(BACKEND_UNAVAILABLE))
        }
    }
    /// One bounded FIEMAP_FLAG_SYNC query. This can initiate writeback.
    pub fn fiemap_page(&self, start: u64, end: u64) -> Result<Observed<LayoutPage>, Error> {
        if start >= end {
            return Ok(Observed::Ready(LayoutPage {
                extents: Vec::new(),
            }));
        }
        #[cfg(all(target_os = "linux", feature = "file-comparison"))]
        {
            linux::page(self, start, end)
        }
        #[cfg(not(all(target_os = "linux", feature = "file-comparison")))]
        {
            Ok(Observed::Unsupported(BACKEND_UNAVAILABLE))
        }
    }
}

/// Streaming clipping/hole normalizer. The caller supplies the actual page
/// acquisition, enabling precise after-cache instrumentation without ambient I/O.
#[derive(Debug, Default)]
pub struct LayoutCursor {
    offset: u64,
    page: Vec<RawExtent>,
    index: usize,
    pages: usize,
    last_end: u64,
    rejected_flags: u32,
}
impl LayoutCursor {
    /// Current raw-page allocation, independent of logical query coverage.
    pub fn owned_capacity(&self) -> usize {
        self.page.capacity() * std::mem::size_of::<RawExtent>()
    }
    pub fn offset(&self) -> u64 {
        self.offset
    }
    /// Raw `FIEMAP_EXTENT_*` flags from the most recent extent rejected by [`Self::next`]
    /// (`0` if the most recent step succeeded or failed for a non-flag reason).
    pub fn rejected_flags(&self) -> u32 {
        self.rejected_flags
    }
    pub fn next<E>(
        &mut self,
        end: u64,
        mut read: impl FnMut(u64, u64) -> Result<Observed<LayoutPage>, E>,
    ) -> Result<Observed<Option<LayoutRun>>, E> {
        self.rejected_flags = 0;
        if self.offset >= end {
            return Ok(Observed::Ready(None));
        }
        if self.index >= self.page.len() {
            if self.pages == MAX_PAGES {
                return Ok(Observed::Unresolved(OBSERVATION_LIMIT));
            }
            let page = match read(self.offset, end)? {
                Observed::Ready(p) => p.extents,
                Observed::Unsupported(c) => return Ok(Observed::Unsupported(c)),
                Observed::Unresolved(c) => return Ok(Observed::Unresolved(c)),
            };
            if page.len() > PAGE_EXTENTS {
                return Ok(Observed::Unresolved(UNRESOLVED_MAPPING));
            }
            self.page = page.into_boxed_slice().into_vec();
            self.pages += 1;
            self.index = 0;
            // Validate the page's raw ordering before accepting any result.
            let mut previous = self.last_end;
            for (i, e) in self.page.iter().enumerate() {
                let Some(stop) = e.logical.checked_add(e.length) else {
                    return Ok(Observed::Unresolved(UNRESOLVED_MAPPING));
                };
                if e.length == 0
                    || stop <= self.offset
                    || (e.logical < previous && !(i == 0 && previous == 0))
                    || (e.flags & 1 != 0 && i + 1 != self.page.len())
                {
                    return Ok(Observed::Unresolved(UNRESOLVED_MAPPING));
                }
                previous = stop;
            }
            self.last_end = previous;
        }
        if self.page.is_empty() {
            let run = LayoutRun {
                logical: self.offset,
                length: end - self.offset,
                physical: None,
            };
            self.offset = end;
            return Ok(Observed::Ready(Some(run)));
        }
        let e = self.page[self.index];
        if e.logical > self.offset {
            let stop = e.logical.min(end);
            let run = LayoutRun {
                logical: self.offset,
                length: stop - self.offset,
                physical: None,
            };
            self.offset = stop;
            return Ok(Observed::Ready(Some(run)));
        }
        if e.flags & (2 | 4) != 0 {
            self.rejected_flags = e.flags;
            return Ok(Observed::Unresolved(UNRESOLVED_MAPPING));
        }
        if e.flags & !(1 | 0x2000) != 0 {
            self.rejected_flags = e.flags;
            return Ok(Observed::Unsupported(UNSUPPORTED_MAPPING));
        }
        let Some(raw_end) = e.logical.checked_add(e.length) else {
            return Ok(Observed::Unresolved(UNRESOLVED_MAPPING));
        };
        let Some(physical) = e.physical.checked_add(self.offset - e.logical) else {
            return Ok(Observed::Unresolved(UNRESOLVED_MAPPING));
        };
        let stop = raw_end.min(end);
        if physical.checked_add(stop - self.offset).is_none() {
            return Ok(Observed::Unresolved(UNRESOLVED_MAPPING));
        }
        let run = LayoutRun {
            logical: self.offset,
            length: stop - self.offset,
            physical: Some(physical),
        };
        self.offset = stop;
        if stop == raw_end {
            self.index += 1;
        }
        Ok(Observed::Ready(Some(run)))
    }
}

/// Canonical layout-linear-v1 encoder. Keep its pending run across pages AND
/// artificial sample boundaries; finish only at the encoder's actual EOF.
#[derive(Clone, Debug)]
pub struct LayoutEncoder {
    pending: Option<LayoutRun>,
    count: u64,
    offset: u64,
    eof: u64,
}
impl LayoutEncoder {
    pub fn new(eof: u64, mut emit: impl FnMut(&[u8])) -> Self {
        emit(b"diff-dirs.layout\0");
        emit(&1_u16.to_le_bytes());
        emit(&1_u16.to_le_bytes());
        emit(&eof.to_le_bytes());
        Self {
            pending: None,
            count: 0,
            offset: 0,
            eof,
        }
    }
    pub fn push(&mut self, run: LayoutRun, mut emit: impl FnMut(&[u8])) -> bool {
        if run.length == 0
            || run.logical != self.offset
            || run.length > self.eof.saturating_sub(self.offset)
            || run
                .physical
                .is_some_and(|p| p.checked_add(run.length).is_none())
        {
            return false;
        }
        self.offset += run.length;
        if let Some(p) = &mut self.pending {
            let adjacent = match (p.physical, run.physical) {
                (None, None) => true,
                (Some(a), Some(b)) => a.checked_add(p.length) == Some(b),
                _ => false,
            };
            if adjacent {
                p.length += run.length;
                return true;
            }
        }
        self.flush(&mut emit);
        self.pending = Some(run);
        true
    }
    fn flush(&mut self, emit: &mut impl FnMut(&[u8])) {
        if let Some(run) = self.pending.take() {
            emit(&[if run.physical.is_some() { 1 } else { 2 }]);
            emit(&run.logical.to_le_bytes());
            emit(&run.length.to_le_bytes());
            if let Some(p) = run.physical {
                emit(&p.to_le_bytes());
            }
            self.count += 1;
        }
    }
    pub fn finish(mut self, mut emit: impl FnMut(&[u8])) -> bool {
        if self.offset != self.eof {
            return false;
        }
        self.flush(&mut emit);
        emit(&[0]);
        emit(&self.count.to_le_bytes());
        true
    }
}

#[cfg(all(target_os = "linux", feature = "file-comparison"))]
mod linux {
    use super::*;
    use std::os::fd::AsRawFd;
    #[repr(C)]
    struct FsInfo {
        max_id: u64,
        devices: u64,
        fsid: [u8; 16],
        rest: [u8; 992],
    }
    #[repr(C)]
    struct Timespec {
        sec: u64,
        nsec: u32,
    }
    #[repr(C)]
    struct SubvolInfo {
        tree: u64,
        name: [u8; 256],
        parent: u64,
        dir: u64,
        generation: u64,
        flags: u64,
        uuids: [u8; 48],
        transids: [u64; 4],
        times: [Timespec; 4],
        reserved: [u64; 8],
    }
    #[repr(C)]
    struct Header {
        start: u64,
        length: u64,
        flags: u32,
        mapped: u32,
        count: u32,
        reserved: u32,
    }
    #[repr(C)]
    struct Buffer {
        header: Header,
        extents: [RawExtent; PAGE_EXTENTS],
    }
    // Absence is not permission failure. EINVAL is accepted only for the known
    // statx unique-mask capability probe, never blanket-classified for ioctls.
    fn absent(e: &std::io::Error) -> bool {
        matches!(
            e.raw_os_error(),
            Some(libc::ENOTTY | libc::EOPNOTSUPP | libc::ENOSYS)
        )
    }
    fn ioctl<T>(
        file: &RegularFile,
        op: libc::c_ulong,
        arg: &mut T,
        name: &'static str,
    ) -> Result<Observed<()>, Error> {
        // SAFETY: requests below encode the exact repr(C) argument size; all
        // buffers are zero-initialized, writable, aligned and live for the call.
        if unsafe { libc::ioctl(file.file.as_raw_fd(), op, arg as *mut T) } == -1 {
            let e = std::io::Error::last_os_error();
            if absent(&e) {
                return Ok(Observed::Unsupported(BACKEND_UNAVAILABLE));
            }
            return Err(Error::io(file.path().to_owned(), name, e));
        }
        Ok(Observed::Ready(()))
    }
    enum DeviceProbeOutcome {
        MountUnsupported(u32),
        Device {
            cached: Observed<CachedBtrfsDevice>,
            unique_mount: Option<u64>,
        },
    }

    fn unique_mount(file: &RegularFile) -> Result<Observed<u64>, Error> {
        // SAFETY: statx writes its complete initialized C output type.
        let mut sx: libc::statx = unsafe { std::mem::zeroed() };
        const UNIQUE: u32 = 0x4000;
        if unsafe {
            libc::statx(
                file.file.as_raw_fd(),
                c"".as_ptr(),
                libc::AT_EMPTY_PATH | libc::AT_SYMLINK_NOFOLLOW,
                UNIQUE,
                &mut sx,
            )
        } != 0
        {
            let e = std::io::Error::last_os_error();
            if absent(&e) || e.raw_os_error() == Some(libc::EINVAL) {
                return Ok(Observed::Unsupported(ADDRESS_DOMAIN));
            }
            return Err(Error::io(
                file.path().to_owned(),
                "inspect comparison mount",
                e,
            ));
        }
        if sx.stx_mask & UNIQUE == 0 {
            return Ok(Observed::Unsupported(ADDRESS_DOMAIN));
        }
        Ok(Observed::Ready(sx.stx_mnt_id))
    }

    fn probe_device_and_mount(file: &RegularFile) -> Result<DeviceProbeOutcome, Error> {
        // SAFETY: fstatfs writes its complete initialized C output type.
        let mut fs: libc::statfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstatfs(file.file.as_raw_fd(), &mut fs) } != 0 {
            return Err(Error::io(
                file.path().to_owned(),
                "inspect comparison filesystem",
                std::io::Error::last_os_error(),
            ));
        }
        if fs.f_type as u64 != 0x9123_683e {
            return Ok(DeviceProbeOutcome::Device {
                cached: Observed::Unsupported(ADDRESS_DOMAIN),
                unique_mount: None,
            });
        }
        let unique_mount = match unique_mount(file)? {
            Observed::Ready(m) => m,
            Observed::Unsupported(c) => return Ok(DeviceProbeOutcome::MountUnsupported(c)),
            Observed::Unresolved(c) => {
                return Ok(DeviceProbeOutcome::Device {
                    cached: Observed::Unresolved(c),
                    unique_mount: None,
                });
            }
        };
        let mut info: FsInfo = unsafe { std::mem::zeroed() };
        match ioctl(
            file,
            rustix::ioctl::opcode::read::<FsInfo>(0x94, 31) as _,
            &mut info,
            "read Btrfs filesystem identity",
        )? {
            Observed::Ready(()) => (),
            other => {
                return Ok(DeviceProbeOutcome::Device {
                    cached: other.map(|()| unreachable!()),
                    unique_mount: None,
                });
            }
        }
        let mut sub: SubvolInfo = unsafe { std::mem::zeroed() };
        match ioctl(
            file,
            rustix::ioctl::opcode::read::<SubvolInfo>(0x94, 60) as _,
            &mut sub,
            "read Btrfs subvolume identity",
        )? {
            Observed::Ready(()) => (),
            other => {
                return Ok(DeviceProbeOutcome::Device {
                    cached: other.map(|()| unreachable!()),
                    unique_mount: None,
                });
            }
        }
        Ok(DeviceProbeOutcome::Device {
            cached: Observed::Ready(CachedBtrfsDevice {
                filesystem: info.fsid,
                subvolume: sub.tree,
            }),
            unique_mount: Some(unique_mount),
        })
    }

    fn finish_from_cached(
        file: &RegularFile,
        cached: Observed<CachedBtrfsDevice>,
    ) -> Result<Observed<LayoutBinding>, Error> {
        match cached {
            Observed::Ready(dev) => match unique_mount(file)? {
                Observed::Ready(unique_mount) => Ok(Observed::Ready(LayoutBinding {
                    domain: LayoutDomain {
                        unique_mount,
                        filesystem: dev.filesystem,
                    },
                    subvolume: dev.subvolume,
                    inode: file.stamp().inode,
                })),
                Observed::Unsupported(c) => Ok(Observed::Unsupported(c)),
                Observed::Unresolved(c) => Ok(Observed::Unresolved(c)),
            },
            Observed::Unsupported(c) => Ok(Observed::Unsupported(c)),
            Observed::Unresolved(c) => Ok(Observed::Unresolved(c)),
        }
    }

    fn finish_from_probe(
        file: &RegularFile,
        outcome: DeviceProbeOutcome,
    ) -> Observed<LayoutBinding> {
        match outcome {
            DeviceProbeOutcome::MountUnsupported(c) => Observed::Unsupported(c),
            DeviceProbeOutcome::Device {
                cached,
                unique_mount,
            } => match cached {
                Observed::Ready(dev) => Observed::Ready(LayoutBinding {
                    domain: LayoutDomain {
                        unique_mount: unique_mount.expect("unique_mount probed for Ready device"),
                        filesystem: dev.filesystem,
                    },
                    subvolume: dev.subvolume,
                    inode: file.stamp().inode,
                }),
                Observed::Unsupported(c) => Observed::Unsupported(c),
                Observed::Unresolved(c) => Observed::Unresolved(c),
            },
        }
    }

    pub(super) fn binding(file: &RegularFile) -> Result<Observed<LayoutBinding>, Error> {
        let outcome = probe_device_and_mount(file)?;
        Ok(finish_from_probe(file, outcome))
    }

    pub(super) fn binding_cached(
        file: &RegularFile,
        cache: &mut LayoutBindingCache,
    ) -> Result<Observed<LayoutBinding>, Error> {
        let dev = file.stamp().device;
        if let Some(cached) = cache.lookup_device(dev) {
            return finish_from_cached(file, cached);
        }
        let outcome = probe_device_and_mount(file)?;
        if let DeviceProbeOutcome::Device { cached, .. } = &outcome {
            cache.record_device(dev, cached.clone());
        }
        Ok(finish_from_probe(file, outcome))
    }

    pub(super) fn binding_with_resources(
        file: &RegularFile,
        resources: &crate::ObservationResources,
    ) -> Result<Observed<LayoutBinding>, Error> {
        let dev = file.stamp().device;
        if let Some(cached) = resources.lookup_layout_device(dev) {
            return finish_from_cached(file, cached);
        }
        let outcome = probe_device_and_mount(file)?;
        if let DeviceProbeOutcome::Device { cached, .. } = &outcome {
            resources.record_layout_device(dev, cached.clone());
        }
        Ok(finish_from_probe(file, outcome))
    }
    pub(super) fn page(
        file: &RegularFile,
        start: u64,
        end: u64,
    ) -> Result<Observed<LayoutPage>, Error> {
        let mut buffer = Buffer {
            header: Header {
                start,
                length: end - start,
                flags: 1,
                mapped: 0,
                count: PAGE_EXTENTS as u32,
                reserved: 0,
            },
            extents: [RawExtent::default(); PAGE_EXTENTS],
        };
        match ioctl(
            file,
            rustix::ioctl::opcode::read_write::<Header>(b'f', 11) as _,
            &mut buffer,
            "read FIEMAP (SYNC)",
        )? {
            Observed::Ready(()) => (),
            other => return Ok(other.map(|()| unreachable!())),
        }
        if buffer.header.mapped as usize > PAGE_EXTENTS {
            return Ok(Observed::Unresolved(UNRESOLVED_MAPPING));
        }
        Ok(Observed::Ready(LayoutPage {
            extents: buffer.extents[..buffer.header.mapped as usize].to_vec(),
        }))
    }
    #[test]
    fn abi_sizes() {
        assert_eq!(std::mem::size_of::<FsInfo>(), 1024);
        assert_eq!(std::mem::size_of::<SubvolInfo>(), 504);
        assert_eq!(std::mem::size_of::<Header>(), 32);
        assert_eq!(std::mem::size_of::<RawExtent>(), 56);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::convert::Infallible;
    fn bytes(eof: u64, runs: &[LayoutRun]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = LayoutEncoder::new(eof, |b| bytes.extend_from_slice(b));
        for &run in runs {
            assert!(encoder.push(run, |b| bytes.extend_from_slice(b)));
        }
        assert!(encoder.finish(|b| bytes.extend_from_slice(b)));
        bytes
    }
    fn collect(pages: Vec<Vec<RawExtent>>, end: u64) -> Observed<Vec<LayoutRun>> {
        let mut cursor = LayoutCursor::default();
        let mut pages = pages.into_iter();
        let mut runs = Vec::new();
        loop {
            match cursor
                .next(end, |_, _| {
                    Ok::<_, Infallible>(Observed::Ready(LayoutPage {
                        extents: pages.next().unwrap_or_default(),
                    }))
                })
                .unwrap()
            {
                Observed::Ready(Some(r)) => runs.push(r),
                Observed::Ready(None) => return Observed::Ready(runs),
                other => return other.map(|_| unreachable!()),
            }
        }
    }
    #[test]
    fn canonical_segmentation_holes_empty_and_exact_eof() {
        let whole = [LayoutRun {
            logical: 0,
            length: 100,
            physical: Some(1000),
        }];
        let split = [
            LayoutRun {
                logical: 0,
                length: 31,
                physical: Some(1000),
            },
            LayoutRun {
                logical: 31,
                length: 69,
                physical: Some(1031),
            },
        ];
        assert_eq!(bytes(100, &whole), bytes(100, &split));
        assert_eq!(bytes(0, &[]).len(), 38);
        assert_eq!(bytes(100, &whole).len(), 63);
        let Observed::Ready(runs) = collect(
            vec![
                vec![RawExtent::new(10, 100, 20, 0)],
                vec![RawExtent::new(30, 120, 1000, 1)],
            ],
            100,
        ) else {
            panic!()
        };
        assert_eq!(
            bytes(100, &runs),
            bytes(
                100,
                &[
                    LayoutRun {
                        logical: 0,
                        length: 10,
                        physical: None
                    },
                    LayoutRun {
                        logical: 10,
                        length: 90,
                        physical: Some(100)
                    }
                ]
            )
        );
        assert_eq!(
            collect(vec![vec![]], 100),
            Observed::Ready(vec![LayoutRun {
                logical: 0,
                length: 100,
                physical: None
            }])
        );
    }
    #[test]
    fn sample_boundary_does_not_split_the_full_pending_run() {
        let mut cursor = LayoutCursor::default();
        let mut calls = 0;
        let mut query = |_, _| {
            calls += 1;
            Ok::<_, Infallible>(Observed::Ready(LayoutPage {
                extents: vec![RawExtent::new(0, 4096, 10000, 1 | 0x2000)],
            }))
        };
        let mut full = Vec::new();
        let mut encoder = LayoutEncoder::new(10000, |b| full.extend_from_slice(b));
        for end in [1234, 10000] {
            while let Observed::Ready(Some(run)) = cursor.next(end, &mut query).unwrap() {
                assert!(encoder.push(run, |b| full.extend_from_slice(b)));
            }
        }
        assert!(encoder.finish(|b| full.extend_from_slice(b)));
        assert_eq!(
            full,
            bytes(
                10000,
                &[LayoutRun {
                    logical: 0,
                    length: 10000,
                    physical: Some(4096)
                }]
            )
        );
        assert_eq!(calls, 1);
    }
    #[test]
    fn invalid_ranges_flags_limits_and_no_progress_never_succeed() {
        for raw in [
            RawExtent::new(0, 0, 0, 0),
            RawExtent::new(u64::MAX - 1, 0, 5, 0),
            RawExtent::new(0, u64::MAX, 10, 0),
        ] {
            assert!(matches!(
                collect(vec![vec![raw]], 100),
                Observed::Unresolved(_)
            ));
        }
        for flag in [8, 0x80, 0x100, 0x200, 0x800, 0x1000, 0x4000, 0x80000000] {
            assert_eq!(
                collect(vec![vec![RawExtent::new(0, 10, 100, flag)]], 100),
                Observed::Unsupported(UNSUPPORTED_MAPPING)
            );
        }
        for flag in [2, 4] {
            assert_eq!(
                collect(vec![vec![RawExtent::new(0, 10, 100, flag)]], 100),
                Observed::Unresolved(UNRESOLVED_MAPPING)
            );
        }
        assert!(matches!(
            collect(
                vec![vec![
                    RawExtent::new(0, 10, 60, 0),
                    RawExtent::new(50, 70, 50, 1)
                ]],
                100
            ),
            Observed::Unresolved(_)
        ));
        assert!(matches!(
            collect(
                vec![
                    vec![RawExtent::new(0, 10, 50, 0)],
                    vec![RawExtent::new(0, 10, 50, 0)]
                ],
                100
            ),
            Observed::Unresolved(_)
        ));
        assert!(matches!(
            collect(
                vec![vec![
                    RawExtent::new(0, 10, 50, 1),
                    RawExtent::new(50, 70, 50, 0)
                ]],
                100
            ),
            Observed::Unresolved(_)
        ));
        let mut cursor = LayoutCursor::default();
        for offset in 0..MAX_PAGES as u64 {
            assert!(matches!(
                cursor
                    .next(u64::MAX, |a, _| Ok::<_, Infallible>(Observed::Ready(
                        LayoutPage {
                            extents: vec![RawExtent::new(a, offset, 1, 0)]
                        }
                    )))
                    .unwrap(),
                Observed::Ready(Some(_))
            ));
        }
        assert_eq!(
            cursor
                .next(
                    u64::MAX,
                    |_, _| -> Result<Observed<LayoutPage>, Infallible> {
                        panic!("limit prevents query")
                    }
                )
                .unwrap(),
            Observed::Unresolved(OBSERVATION_LIMIT)
        );
    }

    #[test]
    fn layout_binding_cache_tracks_distinct_devices_and_stays_zero_alloc_when_empty() {
        let mut cache = LayoutBindingCache::new();
        assert!(cache.is_empty());
        assert_eq!(cache.len(), 0);
        assert_eq!(cache.hits(), 0);
        assert_eq!(cache.misses(), 0);
        assert_eq!(
            cache.entries.capacity(),
            0,
            "empty cache must perform zero heap allocation"
        );

        let dev_a = CachedBtrfsDevice {
            filesystem: [0x11; 16],
            subvolume: 256,
        };
        let dev_b = CachedBtrfsDevice {
            filesystem: [0x11; 16],
            subvolume: 257,
        };
        assert_eq!(cache.lookup_device(10), None);
        cache.record_device(10, Observed::Ready(dev_a));
        cache.record_device(11, Observed::Ready(dev_b));
        cache.record_device(12, Observed::Unsupported(crate::file::ADDRESS_DOMAIN));
        assert_eq!(cache.len(), 3);
        assert_eq!(cache.misses(), 3);
        assert_eq!(cache.hits(), 0);

        assert_eq!(cache.lookup_device(10), Some(Observed::Ready(dev_a)));
        assert_eq!(cache.lookup_device(11), Some(Observed::Ready(dev_b)));
        assert_eq!(
            cache.lookup_device(12),
            Some(Observed::Unsupported(crate::file::ADDRESS_DOMAIN))
        );
        assert_eq!(cache.hits(), 3);
        assert_eq!(cache.misses(), 3);

        cache.clear();
        assert!(cache.is_empty());
        assert_eq!(cache.hits(), 0);
        assert_eq!(cache.misses(), 0);
    }

    #[cfg(all(target_os = "linux", feature = "file-comparison"))]
    #[test]
    fn layout_binding_cached_matches_uncached_and_isolates_distinct_devices() {
        use crate::ObservationResources;
        use crate::test_support::{Fixture, file};

        let target_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
        let primary = if target_dir.is_dir() {
            Fixture::new_in(&target_dir)
        } else {
            Fixture::new()
        };
        let paths = [
            primary.original.join("a.bin"),
            primary.original.join("b.bin"),
            primary.target.join("c.bin"),
        ];
        for (idx, path) in paths.iter().enumerate() {
            file(path, &vec![(idx as u8) + 1; 8192]);
        }

        let open = |path: &std::path::Path| -> RegularFile {
            let meta = std::fs::symlink_metadata(path).unwrap();
            match RegularFile::open(path, &meta).unwrap() {
                Observed::Ready(rf) => rf,
                other => panic!("expected regular file {path:?}, got {other:?}"),
            }
        };

        let mut cache = LayoutBindingCache::new();
        let resources = ObservationResources::default();
        assert_eq!(resources.layout_binding_cache_stats(), (0, 0, 0));

        let files: Vec<RegularFile> = paths.iter().map(|p| open(p)).collect();
        let expected: Vec<Observed<LayoutBinding>> =
            files.iter().map(|f| f.layout_binding().unwrap()).collect();

        for (rf, exp) in files.iter().zip(expected.iter()) {
            assert_eq!(&rf.layout_binding_cached(&mut cache).unwrap(), exp);
            assert_eq!(&resources.layout_binding(rf).unwrap(), exp);
        }
        assert_eq!(cache.len(), 1, "all three files share one st_dev");
        assert_eq!(
            cache.misses(),
            1,
            "device-scoped probe runs once per st_dev"
        );
        assert_eq!(cache.hits(), 2, "remaining files hit st_dev cache");
        assert_eq!(resources.layout_binding_cache_stats(), (1, 2, 1));

        // Cross-device isolation: probe a distinct mount/st_dev (e.g. tmpfs `/tmp` vs Btrfs workspace).
        let secondary = Fixture::new();
        let sec_a_path = secondary.original.join("sec_a.bin");
        let sec_b_path = secondary.original.join("sec_b.bin");
        file(&sec_a_path, &[0xAA; 4096]);
        file(&sec_b_path, &[0xBB; 4096]);
        let sec_a = open(&sec_a_path);
        let sec_b = open(&sec_b_path);

        if sec_a.stamp().device != files[0].stamp().device {
            let exp_a = sec_a.layout_binding().unwrap();
            let exp_b = sec_b.layout_binding().unwrap();
            assert_eq!(sec_a.layout_binding_cached(&mut cache).unwrap(), exp_a);
            assert_eq!(sec_b.layout_binding_cached(&mut cache).unwrap(), exp_b);
            assert_eq!(cache.len(), 2);
            assert_eq!(cache.misses(), 2);
            assert_eq!(cache.hits(), 3);

            // Re-probing the primary device still returns its exact isolated binding as a cache hit.
            assert_eq!(
                files[0].layout_binding_cached(&mut cache).unwrap(),
                expected[0]
            );
            assert_eq!(cache.misses(), 2);
            assert_eq!(cache.hits(), 4);

            assert_eq!(resources.layout_binding(&sec_a).unwrap(), exp_a);
            assert_eq!(resources.layout_binding(&sec_b).unwrap(), exp_b);
            assert_eq!(resources.layout_binding(&files[0]).unwrap(), expected[0]);
            assert_eq!(resources.layout_binding_cache_stats(), (2, 4, 2));
        }
    }
}
