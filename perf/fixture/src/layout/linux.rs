//! Native 64-bit Linux UAPI, checked against linux/v7.1 and host C headers.
//! GET_SUBVOL_INFO uses the fd inode's containing root (not only root directories).
use super::*;
use std::ffi::{CStr, CString};
use std::fs::{self, File, Metadata, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

const BTRFS_MAGIC: i64 = 0x9123683e;
#[repr(C)]
struct FsInfo {
    max_id: u64,
    num_devices: u64,
    fsid: [u8; 16],
    nodesize: u32,
    sectorsize: u32,
    clone_alignment: u32,
    csum_type: u16,
    csum_size: u16,
    flags: u64,
    generation: u64,
    metadata_uuid: [u8; 16],
    reserved: [u8; 944],
}
#[repr(C)]
struct Timespec {
    seconds: u64,
    nanos: u32,
    padding: u32,
}
#[repr(C)]
struct SubvolInfo {
    treeid: u64,
    name: [u8; 256],
    parent_id: u64,
    dirid: u64,
    generation: u64,
    flags: u64,
    uuid: [u8; 16],
    parent_uuid: [u8; 16],
    received_uuid: [u8; 16],
    ctransid: u64,
    otransid: u64,
    stransid: u64,
    rtransid: u64,
    ctime: Timespec,
    otime: Timespec,
    stime: Timespec,
    rtime: Timespec,
    reserved: [u64; 8],
}
#[repr(C)]
#[derive(Default)]
struct Header {
    start: u64,
    length: u64,
    flags: u32,
    mapped: u32,
    count: u32,
    reserved: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Extent {
    logical: u64,
    physical: u64,
    length: u64,
    reserved64: [u64; 2],
    flags: u32,
    reserved: [u32; 3],
}
#[repr(C)]
struct Page {
    header: Header,
    extents: [Extent; 256],
}

enum ProbeError {
    Capability(Issue),
    Io(&'static str, io::Error),
}
fn absence(error: &io::Error) -> bool {
    matches!(
        error.raw_os_error(),
        Some(libc::ENOTTY | libc::EOPNOTSUPP | libc::ENOSYS)
    )
}

fn unique_mount(fd: i32, name: &CStr, flags: i32) -> Result<u64, ProbeError> {
    let mut stat = std::mem::MaybeUninit::<libc::statx>::zeroed();
    // SAFETY: valid C string and output storage; AT_EMPTY_PATH associates fd queries
    // with the opened file. A separate NOFOLLOW name query checks final routing.
    if unsafe {
        libc::statx(
            fd,
            name.as_ptr(),
            flags,
            libc::STATX_MNT_ID_UNIQUE,
            stat.as_mut_ptr(),
        )
    } != 0
    {
        let error = io::Error::last_os_error();
        if absence(&error) || error.raw_os_error() == Some(libc::EINVAL) {
            return Err(ProbeError::Capability(Issue::unsupported(
                Reason::UniqueMountId,
                format!("STATX_MNT_ID_UNIQUE unavailable: {error}"),
            )));
        }
        return Err(ProbeError::Io("statx unique mount ID", error));
    }
    // SAFETY: successful statx initialized its output.
    let stat = unsafe { stat.assume_init() };
    if stat.stx_mask & libc::STATX_MNT_ID_UNIQUE == 0 || stat.stx_mnt_id == 0 {
        return Err(ProbeError::Capability(Issue::unsupported(
            Reason::UniqueMountId,
            "statx did not return the UNIQUE mount ID bit/value",
        )));
    }
    Ok(stat.stx_mnt_id)
}

fn binding(file: &File) -> Result<ObjectBinding, ProbeError> {
    let meta = file
        .metadata()
        .map_err(|e| ProbeError::Io("fstat binding", e))?;
    if !meta.is_file() {
        return Err(ProbeError::Capability(Issue::unresolved(
            Reason::NotRegular,
            0,
            "opened object is not regular",
        )));
    }
    let mount_id = unique_mount(
        file.as_raw_fd(),
        c"",
        libc::AT_EMPTY_PATH | libc::AT_SYMLINK_NOFOLLOW,
    )?;
    let mut info = std::mem::MaybeUninit::<FsInfo>::zeroed();
    // SAFETY: zeroed UAPI input/output storage (flags=0), live descriptor, correct _IOR size.
    if unsafe {
        libc::ioctl(
            file.as_raw_fd(),
            libc::_IOR::<FsInfo>(0x94, 31),
            info.as_mut_ptr(),
        )
    } < 0
    {
        let e = io::Error::last_os_error();
        return if absence(&e) {
            Err(ProbeError::Capability(Issue::unsupported(
                Reason::FilesystemIdentity,
                format!("BTRFS_IOC_FS_INFO unavailable: {e}"),
            )))
        } else {
            Err(ProbeError::Io("BTRFS_IOC_FS_INFO", e))
        };
    }
    // SAFETY: successful ioctl initialized the complete fixed-size structure.
    let info = unsafe { info.assume_init() };
    if info.fsid == [0; 16]
        || info.sectorsize < 512
        || info.sectorsize > 65536
        || !info.sectorsize.is_power_of_two()
    {
        return Err(ProbeError::Capability(Issue::unresolved(
            Reason::FilesystemIdentity,
            0,
            "invalid filesystem UUID/sector size in FS_INFO",
        )));
    }
    let mut subvol = std::mem::MaybeUninit::<SubvolInfo>::zeroed();
    // SAFETY: valid output storage and live regular descriptor. Kernel ioctl.c
    // dispatches to get_subvol_info(inode), selecting BTRFS_I(inode)->root.
    // GET_SUBVOL_INFO can return positive 1 after a successful non-exact
    // ROOT_BACKREF search. Only a negative libc ioctl result is an error.
    if unsafe {
        libc::ioctl(
            file.as_raw_fd(),
            libc::_IOR::<SubvolInfo>(0x94, 60),
            subvol.as_mut_ptr(),
        )
    } < 0
    {
        let e = io::Error::last_os_error();
        return if absence(&e) {
            Err(ProbeError::Capability(Issue::unsupported(
                Reason::SubvolumeIdentity,
                format!("GET_SUBVOL_INFO unavailable: {e}"),
            )))
        } else {
            Err(ProbeError::Io("BTRFS_IOC_GET_SUBVOL_INFO", e))
        };
    }
    // SAFETY: successful ioctl initialized output; top-level subvolume UUID may be zero.
    let subvol = unsafe { subvol.assume_init() };
    if subvol.treeid == 0 {
        return Err(ProbeError::Capability(Issue::unresolved(
            Reason::SubvolumeIdentity,
            0,
            "zero containing subvolume ID",
        )));
    }
    let boot = match fs::read_to_string("/proc/sys/kernel/random/boot_id") {
        Ok(boot) => boot.trim().to_string(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err(ProbeError::Capability(Issue::unsupported(
                Reason::BootIdentity,
                "kernel boot identity unavailable",
            )));
        }
        Err(e) => return Err(ProbeError::Io("read kernel boot identity", e)),
    };
    if boot.len() != 36 {
        return Err(ProbeError::Capability(Issue::unresolved(
            Reason::BootIdentity,
            0,
            "invalid boot identity",
        )));
    }
    Ok(ObjectBinding {
        domain: Domain {
            boot_id: boot,
            unique_mount_id: mount_id,
            filesystem_id: info.fsid,
            sector_size: info.sectorsize,
        },
        subvolume_id: subvol.treeid,
        subvolume_uuid: subvol.uuid,
        inode: meta.ino(),
        device: meta.dev(),
        size: meta.len(),
        mode: meta.mode(),
        mtime_seconds: meta.mtime(),
        mtime_nanoseconds: meta.mtime_nsec(),
        ctime_seconds: meta.ctime(),
        ctime_nanoseconds: meta.ctime_nsec(),
    })
}

fn same_metadata(a: &Metadata, b: &ObjectBinding) -> bool {
    a.is_file()
        && a.dev() == b.device
        && a.ino() == b.inode
        && a.len() == b.size
        && a.mode() == b.mode
        && a.mtime() == b.mtime_seconds
        && a.mtime_nsec() == b.mtime_nanoseconds
        && a.ctime() == b.ctime_seconds
        && a.ctime_nsec() == b.ctime_nanoseconds
}

fn probe_result(
    result: Result<ObjectBinding, ProbeError>,
    observation: &mut Observation,
) -> Result<Option<ObjectBinding>, AcquireError> {
    match result {
        Ok(b) => Ok(Some(b)),
        Err(ProbeError::Capability(issue)) => {
            observation.terminal = Some(issue);
            Ok(None)
        }
        Err(ProbeError::Io(operation, e)) => Err(AcquireError::new(
            operation,
            &observation.path,
            e,
            observation,
        )),
    }
}

pub(super) fn acquire(mut o: Observation) -> Result<Observation, AcquireError> {
    let io_error = |operation, e, o: &Observation| AcquireError::new(operation, &o.path, e, o);
    let admitted = fs::symlink_metadata(&o.path).map_err(|e| io_error("lstat admission", e, &o))?;
    o.size = Some(admitted.len());
    if !admitted.is_file() {
        o.terminal = Some(Issue::unresolved(
            Reason::NotRegular,
            0,
            "no-follow admission is not a regular file",
        ));
        return Ok(o);
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(&o.path)
        .map_err(|e| io_error("open regular no-follow", e, &o))?;
    let mut stat = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: valid live descriptor and adequate writable statfs storage.
    if unsafe { libc::fstatfs(file.as_raw_fd(), stat.as_mut_ptr()) } != 0 {
        return Err(io_error(
            "fstatfs filesystem type",
            io::Error::last_os_error(),
            &o,
        ));
    }
    // SAFETY: successful fstatfs initialized output.
    let magic = unsafe { stat.assume_init() }.f_type;
    o.filesystem_type = Some(magic);
    if magic != BTRFS_MAGIC {
        o.terminal = Some(Issue::unsupported(
            Reason::Filesystem,
            format!("filesystem type {magic:#x} is not Btrfs"),
        ));
        return Ok(o);
    }
    let Some(before) = probe_result(binding(&file), &mut o)? else {
        return Ok(o);
    };
    o.size = Some(before.size);
    if !same_metadata(&admitted, &before) {
        o.terminal = Some(Issue::unresolved(
            Reason::ObservedChange,
            0,
            "name/admitted descriptor changed before mapping",
        ));
        return Ok(o);
    }
    o.before = Some(before);
    let end = o.scope.end(o.size.unwrap());
    while o.coverage_end < end {
        if o.pages.len() >= o.limits.max_pages as usize {
            o.terminal = Some(Issue::unresolved(
                Reason::PageLimit,
                o.coverage_end,
                "bounded FIEMAP page limit reached",
            ));
            break;
        }
        let remaining = o.limits.max_extents as usize - o.raw_extents();
        if remaining == 0 {
            o.terminal = Some(Issue::unresolved(
                Reason::ExtentLimit,
                o.coverage_end,
                "bounded raw extent limit reached",
            ));
            break;
        }
        let capacity = o.limits.page_extents.min(remaining as u32);
        let mut page = Page {
            header: Header {
                start: o.coverage_end,
                length: end - o.coverage_end,
                flags: SYNC,
                count: capacity,
                ..Header::default()
            },
            extents: [Extent::default(); 256],
        };
        // SAFETY: Page begins with the 32-byte header named by _IOWR; its following
        // array has >=count initialized 56-byte extent slots. Count is never zero.
        if unsafe {
            libc::ioctl(
                file.as_raw_fd(),
                libc::_IOWR::<Header>(u32::from(b'f'), 11),
                &mut page,
            )
        } < 0
        {
            let e = io::Error::last_os_error();
            if absence(&e) || e.raw_os_error() == Some(libc::EBADR) {
                o.terminal = Some(Issue::unsupported(
                    if e.raw_os_error() == Some(libc::EBADR) {
                        Reason::SyncRejected
                    } else {
                        Reason::FiemapUnavailable
                    },
                    format!(
                        "FIEMAP SYNC failed: {e}; returned flags {:#x}",
                        page.header.flags
                    ),
                ));
                break;
            }
            return Err(io_error("FS_IOC_FIEMAP SYNC", e, &o));
        }
        let raw = RawPage {
            start: page.header.start,
            length: page.header.length,
            input_flags: SYNC,
            output_flags: page.header.flags,
            capacity,
            reported_extents: page.header.mapped,
            extents: page
                .extents
                .iter()
                .take(page.header.mapped.min(capacity) as usize)
                .map(|e| RawExtent {
                    logical: e.logical,
                    physical: e.physical,
                    length: e.length,
                    flags: e.flags,
                })
                .collect(),
        };
        let coverage = reference::page_coverage(&raw, o.coverage_end, end);
        o.pages.push(raw);
        if page.header.count != capacity {
            o.terminal = Some(Issue::unresolved(
                Reason::MalformedPage,
                o.coverage_end,
                "kernel changed the input extent capacity",
            ));
            break;
        }
        match coverage {
            Ok((next, complete)) => {
                o.coverage_end = next;
                if complete {
                    break;
                }
            }
            Err(issue) => {
                o.terminal = Some(issue);
                break;
            }
        }
    }
    let Some(after) = probe_result(binding(&file), &mut o)? else {
        return Ok(o);
    };
    let stable_fd = Some(&after) == o.before.as_ref();
    o.after = Some(after);
    let final_name = match fs::symlink_metadata(&o.path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            o.terminal = Some(Issue::unresolved(
                Reason::ObservedChange,
                0,
                "name disappeared after observation",
            ));
            return Ok(o);
        }
        Err(e) => return Err(io_error("lstat final name", e, &o)),
    };
    let name = CString::new(o.path.as_os_str().as_bytes()).map_err(|e| {
        io_error(
            "encode final name",
            io::Error::new(io::ErrorKind::InvalidInput, e),
            &o,
        )
    })?;
    let name_mount = match unique_mount(libc::AT_FDCWD, &name, libc::AT_SYMLINK_NOFOLLOW) {
        Ok(id) => id,
        Err(ProbeError::Capability(issue)) => {
            o.terminal = Some(issue);
            return Ok(o);
        }
        Err(ProbeError::Io(op, e)) => return Err(io_error(op, e, &o)),
    };
    if !stable_fd
        || !same_metadata(&final_name, o.before.as_ref().unwrap())
        || name_mount != o.before.as_ref().unwrap().domain.unique_mount_id
    {
        o.terminal = Some(Issue::unresolved(
            Reason::ObservedChange,
            0,
            "descriptor/domain/object stamp or no-follow name binding changed",
        ));
    }
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layout_uapi_matches_host_c_headers() {
        let checkout = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .find(|p| p.join("perf/fixture/tests/layout-uapi.c").is_file())
            .unwrap();
        let scratch_root = checkout.join(".test-agent/comparison-fixture/uapi");
        fs::create_dir_all(&scratch_root).unwrap();
        let scratch = tempfile::tempdir_in(scratch_root).unwrap();
        let executable = scratch.path().join("probe");
        let output = match std::process::Command::new("cc")
            .args(["-std=c11", "-Wall", "-Wextra", "-Werror"])
            .arg(checkout.join("perf/fixture/tests/layout-uapi.c"))
            .arg("-o")
            .arg(&executable)
            .output()
        {
            Ok(output) => output,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                eprintln!("CAPABILITY SKIP: host C compiler unavailable for UAPI ABI check");
                return;
            }
            Err(e) => panic!("{e}"),
        };
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let output = std::process::Command::new(executable).output().unwrap();
        assert!(output.status.success());
        let values: Vec<u64> = String::from_utf8(output.stdout)
            .unwrap()
            .split_whitespace()
            .map(|s| s.parse().unwrap())
            .collect();
        assert_eq!(
            values,
            [
                std::mem::size_of::<Header>() as u64,
                std::mem::size_of::<Extent>() as u64,
                std::mem::size_of::<FsInfo>() as u64,
                std::mem::size_of::<SubvolInfo>() as u64,
                libc::_IOWR::<Header>(u32::from(b'f'), 11) as u64,
                libc::_IOR::<FsInfo>(0x94, 31) as u64,
                libc::_IOR::<SubvolInfo>(0x94, 60) as u64,
                u64::from(libc::STATX_MNT_ID_UNIQUE),
                std::mem::offset_of!(FsInfo, sectorsize) as u64,
                std::mem::offset_of!(SubvolInfo, uuid) as u64
            ]
        );
    }
}
